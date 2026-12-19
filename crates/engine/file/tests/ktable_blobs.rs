//! Attachments the session holds as content-addressed blobs (`kition_table_file::blobs`): stored,
//! read back, kept through saves and reopens (a file saved with them is a package carrying the
//! bytes its content names under `assets/<sha256>`), carried to another copy of the document
//! beside the KDM state changes that reference them, and absent from files that never stored one.

use kition_kdm::{Origin, Version};
use kition_table_file::blobs::{self, blob_url};
use kition_table_file::{CreateOptions, FieldSpec, SCHEMA_VERSION, TableFile, TableSpec, container};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// A picture's bytes: a PNG signature and some content.
fn picture(seed: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend((0..512u32).map(|index| (index as u8).wrapping_mul(seed)));
    bytes
}

/// A table "Photos" (Title, Files: attachment) with one record; answers the table id, the record
/// id, and the attachment field's name.
fn photos(file: &mut TableFile) -> (i64, i64, String) {
    file.set_origin(Origin::person("user:test"));
    let table = ok(file.create_table(&TableSpec {
        title: "Photos".into(),
        fields: vec![
            FieldSpec { title: "Title".into(), field_type: "text".into(), primary: true, ..FieldSpec::default() },
            FieldSpec { title: "Files".into(), field_type: "attachment".into(), ..FieldSpec::default() },
        ],
        ..TableSpec::default()
    }));
    let title = table.fields[0].name.clone();
    let files = table.fields[1].name.clone();
    let record = ok(file.create_record(table.id, &values(json!({ title: "Beach" }))));
    (table.id, record.id, files)
}

/// The names of the entries a saved file holds besides `mimetype`, `meta.json` and `content.json`.
fn extra_entries(bytes: &[u8]) -> Vec<String> {
    ok(container::read(bytes)).extra.into_iter().map(|(name, _)| name).collect()
}

#[test]
fn a_stored_blob_reads_back_and_survives_a_reopen() {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let (table_id, record_id, files) = photos(&mut file);
    assert!(ok(file.blob_hashes()).is_empty());
    assert!(extra_entries(&ok(file.content_bytes())).is_empty(), "a file without blobs is no package");

    let bytes = picture(3);
    let info = ok(file.put_blob(&bytes, "image/png", "beach.png"));
    assert_eq!(info.hash, blobs::blob_hash(&bytes));
    assert_eq!((info.mime.as_str(), info.name.as_str(), info.size), ("image/png", "beach.png", bytes.len() as u64));
    // The same bytes again are the same blob, under their first name.
    assert_eq!(ok(file.put_blob(&bytes, "image/png", "copy.png")).name, "beach.png");
    assert_eq!(ok(file.blob_hashes()), vec![info.hash.clone()]);
    assert!(extra_entries(&ok(file.content_bytes())).is_empty(), "a blob no record names is not packed");

    let value = json!([blobs::attachment_value(&info, "beach.png")]);
    let record = ok(file.update_record(table_id, record_id, &values(json!({ files.clone(): value.clone() })), None));
    assert_eq!(record.values[&files], value);
    // Storing a blob is no edit: the handle keeps its undo history.
    assert!(file.can_undo());
    let saved = ok(file.content_bytes());
    assert_eq!(extra_entries(&saved), vec![format!("assets/{}", info.hash)], "the package carries the blob its record names");

    let file = ok(TableFile::open_bytes(&saved));
    let blob = ok(file.blob(&info.hash)).unwrap_or_else(|| panic!("the blob is kept"));
    assert_eq!(blob.bytes, bytes);
    assert_eq!(blob.info, info);
    assert_eq!(ok(file.get_record(table_id, record_id)).values[&files][0]["url"], json!(blob_url(&info.hash)));
    // Blobs need no schema change: the document stays at the one schema this kit reads.
    assert_eq!(ok(file.info()).schema_version, SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(ok(file.blob(&blobs::blob_hash(b"other"))), None);
    assert_eq!(ok(file.blob("not a hash")), None);
    assert_eq!(ok(file.content_bytes()), saved, "saved again unchanged, the same bytes");
}

#[test]
fn blobs_round_trip_through_bytes_in_memory() {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let (table_id, record_id, files) = photos(&mut file);
    assert!(ok(file.blob_hashes()).is_empty());
    let bytes = picture(5);
    let info = ok(file.put_blob(&bytes, "", "sniffed"));
    assert_eq!(info.mime, "image/png", "an untyped blob is typed by its signature");
    ok(file.update_record(table_id, record_id, &values(json!({ files: [blobs::attachment_value(&info, "")] })), None));

    let reopened = ok(TableFile::open_bytes(&ok(file.content_bytes())));
    assert_eq!(ok(reopened.blob(&info.hash)).map(|blob| blob.bytes), Some(bytes));
    assert_eq!(ok(reopened.all_blobs_section()), ok(file.all_blobs_section()));
}

#[test]
fn bad_blobs_are_refused() {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions::default()));
    assert!(file.put_blob(&[], "image/png", "empty.png").is_err());
    assert!(file.put_blob(&vec![0; blobs::MAX_BLOB_BYTES + 1], "", "huge").is_err());
    // A section whose bytes do not hash to their name stores nothing.
    let section = blobs::encode_blob_section([(blobs::blob_hash(b"one").as_str(), b"two".as_slice())]);
    assert!(file.add_blob_section(&section).is_err());
    assert!(ok(file.blob_hashes()).is_empty());
    assert!(file.add_blob_section(&section[..20]).is_err());
}

#[test]
fn two_copies_sync_a_blob_attachment_beside_its_change() {
    let mut here = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let (table_id, record_id, files) = photos(&mut here);
    let mut there = ok(TableFile::create_from_kdm_state_in_memory(&ok(here.export_kdm_state_changes(&Version::empty()))));
    there.set_origin(Origin::person("user:other"));
    let since = there.kdm_state_version();

    // Here, a picture is attached: the blob is stored and the cell names it.
    let bytes = picture(7);
    let info = ok(here.put_blob(&bytes, "image/png", "sunset.png"));
    ok(here.update_record(table_id, record_id, &values(json!({ files.clone(): [blobs::attachment_value(&info, "sunset.png")] })), None));

    // The change names the blob's hash as text (what a relay looks for), and the blob section
    // beside it carries the bytes.
    let changes = ok(here.export_kdm_state_changes(&since));
    assert!(blobs::blob_hash_candidates(&changes).contains(&info.hash));
    let section = ok(here.blobs_for_changes(&changes));
    assert_eq!(blobs::decode_blob_section(&section).ok(), Some(vec![(info.hash.clone(), bytes.clone())]));
    // Changes that name no blob need none.
    assert!(ok(here.blobs_for_changes(&ok(here.export_kdm_state_changes(&here.kdm_state_version())))).is_empty());

    // There, the blobs are added and the changes imported: the attachment shows.
    assert_eq!(ok(there.add_blob_section(&section)), 1);
    assert_eq!(ok(there.add_blob_section(&section)), 0, "known blobs are not stored twice");
    ok(there.import_kdm_state_changes(&changes));
    let record = ok(there.get_record(table_id, record_id));
    assert_eq!(record.values[&files][0]["url"], json!(blob_url(&info.hash)));
    let blob = ok(there.blob(&info.hash)).unwrap_or_else(|| panic!("the copy holds the blob"));
    assert_eq!(blob.bytes, bytes);
    assert_eq!(blob.info.mime, "image/png");
}

#[test]
fn path_attachments_are_left_as_they_are() {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let (table_id, record_id, files) = photos(&mut file);
    let old = json!([{ "url": "/workspace-files/.kition/assets/sha256/ab/abc.png", "name": "old.png", "mimeType": "image/png" }]);
    let record = ok(file.update_record(table_id, record_id, &values(json!({ files.clone(): old.clone() })), None));
    assert_eq!(record.values[&files], old);
    assert!(ok(file.blob_hashes()).is_empty());
}
