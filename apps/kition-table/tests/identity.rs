//! `file.identity` and `file.fork` (Kit Process Protocol section 5.6, KitModel M7a)
//! through the real `kition-table` process: a `.ktable` embeds its document's content
//! (`content.json`, with the document's id, and `meta.json`'s copy of it), so a byte copy of a
//! file is the same document. A host reads the identity a file carries without opening it, and
//! forks a file into a new document: a new docId (in the content and in `meta.json`), the same
//! tables, fields, views and records with their object ids and values, the attachments its
//! records name, and no change log, origin log, record history, deleted object or other history.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_kit_host::{ClientError, HeadlessKit, LaunchOptions};
use kition_table_file::container;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

const LIMIT: Duration = Duration::from_secs(30);

/// Text of a record deleted before the fork: in the source's bytes (its history and its deleted
/// row), not the fork's.
const SECRET: &str = "SECRET-DELETED-BEFORE-THE-FORK";

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-table-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

async fn launch(dir: &Path) -> HeadlessKit {
    let mut options = LaunchOptions::new(env!("CARGO_BIN_EXE_kition-table"));
    options.workspace = Some(dir.to_path_buf());
    HeadlessKit::launch(options).await.unwrap()
}

fn put(doc: &mut TableDocument, name: &str, bytes: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    doc.execute("attachment.add", json!({ "tableId": 1, "name": name, "mimeType": "text/plain", "data": data })).unwrap()["result"].clone()
}

/// The hash of the blob an attachment value names.
fn hash(attachment: &Value) -> String {
    attachment["url"].as_str().unwrap().trim_start_matches("kition-blob:").to_owned()
}

/// A table saved twice: first with two records and the secret one, each with an attachment, then
/// with the secret record deleted. A saved file holds the content, not the history, so the second
/// holds no change row, no deleted row, no record history and not the deleted record's blob.
fn table() -> (Vec<u8>, String, String) {
    let mut doc = TableDocument::create("Plan.ktable", 0, 0).unwrap();
    doc.execute("field.add", json!({ "tableId": 1, "name": "files", "title": "Files", "kind": "attachment" })).unwrap();
    let kept = put(&mut doc, "kept.txt", b"an attachment a record keeps");
    let gone = put(&mut doc, "gone.txt", b"an attachment only the deleted record named");
    doc.execute("record.add", json!({ "tableId": 1, "values": { "title": "Kept", "files": [kept] } })).unwrap();
    doc.execute("record.add", json!({ "tableId": 1, "values": { "title": "Also kept" } })).unwrap();
    let made = doc.execute("record.add", json!({ "tableId": 1, "values": { "title": SECRET, "files": [gone] } })).unwrap();
    let secret = made["result"]["id"].as_i64().unwrap_or_else(|| panic!("a record id: {made}"));
    let first = doc.saved_bytes().unwrap();
    let mut doc = TableDocument::open("Plan.ktable", &first).unwrap();
    doc.execute("record.delete", json!({ "tableId": 1, "recordId": secret })).unwrap();
    (doc.saved_bytes().unwrap(), hash(&kept), hash(&gone))
}

/// Every object of the table with its fields, by id: what must be equal in a fork.
async fn objects(kit: &HeadlessKit, path: &str) -> Value {
    let state = kit.open(path, false, LIMIT).await.unwrap();
    let document = state["documentId"].clone();
    let batch = |request: Value| {
        let mut request = request;
        request["documentId"] = document.clone();
        kit.request("model.batch", request, LIMIT)
    };
    let inventory = batch(json!({ "ops": [], "objects": true })).await.unwrap();
    let ids: Vec<Value> = inventory["objects"].as_array().unwrap().iter().map(|object| object["id"].clone()).collect();
    assert!(ids.len() >= 5, "the base, a table, its fields and two records: {inventory}");
    let load: Vec<Value> = ids.iter().map(|id| json!({ "target": id })).collect();
    let loaded = batch(json!({ "ops": [], "load": load })).await.unwrap();
    kit.request("file.close", json!({ "documentId": document }), LIMIT).await.unwrap();
    json!({ "objects": inventory["objects"], "loaded": loaded["loaded"] })
}

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes())
}

/// The parts of the file at `path`.
fn parts(path: &Path) -> container::Container {
    container::read(&std::fs::read(path).unwrap()).unwrap()
}

/// The names of the entries the file at `path` holds besides `mimetype`, `meta.json` and
/// `content.json`.
fn entries(path: &Path) -> Vec<String> {
    parts(path).extra.into_iter().map(|(name, _)| name).collect()
}

/// What the kit said about a refusal (`error.data.detail`).
fn detail(error: &ClientError) -> String {
    error.data().and_then(|data| data["detail"].as_str()).unwrap_or_default().to_owned()
}

#[tokio::test]
async fn a_table_tells_its_identity_and_forks_into_a_new_document_without_history() {
    let dir = workspace("embedded");
    let (bytes, kept, gone) = table();
    std::fs::write(dir.join("Plan.ktable"), &bytes).unwrap();
    let source = dir.join("Plan.ktable");
    let package = format!("assets/{kept}");
    assert_eq!(entries(&source), vec![package.clone()], "a saved table holds its content and the attachment its record names, no change log");
    assert!(!holds(&parts(&source).content, SECRET), "nor a deleted record");
    let kit = launch(&dir).await;
    assert!(kit.serves("file.identity"), "{}", kit.capabilities());

    // The identity the file carries, read without opening it, and the same for a byte copy.
    let source_id = kit.identity("Plan.ktable", LIMIT).await.unwrap().doc_id.expect("a table file has an identity");
    assert_eq!(TableDocument::open("Plan.ktable", &bytes).unwrap().doc_id(), source_id, "the KDM state's id");
    assert_eq!(parts(&source).meta.doc_id, source_id, "the file records the same document");
    std::fs::copy(&source, dir.join("Copy.ktable")).unwrap();
    assert_eq!(kit.identity("Copy.ktable", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "a byte copy is the same document");

    // A fork is a new document with the same objects, ids and values.
    let fork = kit.fork("Plan.ktable", "Fork.ktable", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.clone().expect("the fork's identity");
    assert_ne!(fork_id, source_id);
    assert_eq!(fork.name, "Fork.ktable");
    assert!(!fork.version.is_empty());
    assert_eq!(kit.identity("Fork.ktable", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "the forked file carries the new id");
    assert_eq!(kit.identity("Plan.ktable", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "the source is unchanged");
    assert_eq!(std::fs::read(&source).unwrap(), bytes, "the source's bytes are unchanged");
    assert_eq!(objects(&kit, "Fork.ktable").await, objects(&kit, "Plan.ktable").await, "the same objects, ids and values");

    // The fork's KDM state travels as a whole (an agent's draft of it: `model.export`, then
    // `model.open`), though it starts at the fork and has no earlier changes.
    let state = kit.open("Fork.ktable", true, LIMIT).await.unwrap();
    let exported = kit.request("model.export", json!({ "documentId": state["documentId"] }), LIMIT).await.unwrap();
    let draft = kit
        .request("model.open", json!({ "name": "Fork.ktable", "snapshot": exported["changes"], "blobs": exported["blobs"] }), LIMIT)
        .await
        .unwrap();
    assert_ne!(draft["documentId"], state["documentId"], "{draft}");
    kit.request("file.close", json!({ "documentId": state["documentId"] }), LIMIT).await.unwrap();

    // The fork's file: the new id everywhere the file names its document, no history of any kind,
    // and the blob its records name, not the one only the deleted record named.
    let forked = dir.join("Fork.ktable");
    let fork_parts = parts(&forked);
    assert_eq!(fork_parts.meta.doc_id, fork_id, "the file records the fork's id");
    let content = String::from_utf8(fork_parts.content.clone()).unwrap();
    assert!(
        content.starts_with(&format!("{{\"kdm\":1,\"kit\":\"kit.table\",\"docId\":\"{fork_id}\"")),
        "the content is the fork's: {}",
        &content[..120]
    );
    assert!(!holds(&fork_parts.content, &source_id), "no earlier identity in the content");
    assert!(!holds(serde_json::to_string(&fork_parts.meta).unwrap().as_bytes(), &source_id), "nor in meta.json");
    assert!(!holds(&fork_parts.content, SECRET), "no deleted record");
    assert!(!entries(&source).contains(&format!("assets/{gone}")), "a saved table keeps only the attachments its records name");
    assert_eq!(entries(&forked), vec![package.clone()], "the fork keeps the attachment its records name, and no change log or history");

    // The fork edits, saves and opens again as any table, under its own id, with its attachment.
    let fork_bytes = std::fs::read(&forked).unwrap();
    let mut opened = TableDocument::open("Fork.ktable", &fork_bytes).unwrap();
    assert_eq!(opened.doc_id(), fork_id);
    let read = opened.execute("attachment.get", json!({ "hash": kept })).unwrap();
    let read = read["result"]["data"].as_str().unwrap_or_default().to_owned();
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(read).unwrap(), b"an attachment a record keeps");
    opened.execute("record.add", json!({ "tableId": 1, "values": { "title": "New" } })).unwrap();
    let edited = opened.saved_bytes().unwrap();
    let mut reopened = TableDocument::open("Fork.ktable", &edited).unwrap();
    assert_eq!(reopened.doc_id(), fork_id);
    let rows = reopened.execute("file.read", json!({ "tableId": 1 })).unwrap()["result"]["rows"].clone();
    assert_eq!(rows.as_array().map(Vec::len), Some(3), "the two records kept and the new one: {rows}");

    // No history: the deleted record's text is in neither file.
    assert!(!holds(&bytes, SECRET) && !holds(&container::read(&bytes).unwrap().content, SECRET), "a saved table holds no history");
    assert!(!holds(&fork_bytes, SECRET) && !holds(&container::read(&fork_bytes).unwrap().content, SECRET), "deleted content does not travel");

    // A fork of a fork is a third document with the same content.
    let again = kit.fork("Fork.ktable", "Again.ktable", LIMIT).await.unwrap().doc_id.expect("the second fork's identity");
    assert!(again != source_id && again != fork_id, "{again}");
    assert_eq!(objects(&kit, "Again.ktable").await, objects(&kit, "Plan.ktable").await);

    // A fork never replaces a file.
    let taken = kit.fork("Plan.ktable", "Fork.ktable", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");
    assert_eq!(std::fs::read(&forked).unwrap(), fork_bytes, "the first fork is kept");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn an_unsaved_table_has_no_identity_and_bytes_that_are_no_table_are_refused() {
    let dir = workspace("plain");
    let kit = launch(&dir).await;
    // An empty `.ktable` (a file made for the kit before it saved one) holds no KDM state.
    std::fs::write(dir.join("New.ktable"), b"").unwrap();
    assert_eq!(kit.identity("New.ktable", LIMIT).await.unwrap().doc_id, None);
    let fork = kit.fork("New.ktable", "NewCopy.ktable", LIMIT).await.unwrap();
    assert_eq!(fork.doc_id, None);
    assert_eq!(std::fs::read(dir.join("NewCopy.ktable")).unwrap(), b"", "a file without a KDM state forks unchanged");

    // Bytes that are not a table are refused, never answered with no identity: text, an SQLite
    // database (what an earlier build wrote), and another kit's Kition document file.
    std::fs::write(dir.join("Text.ktable"), b"words a person wrote elsewhere").unwrap();
    let mut database = b"SQLite format 3\0".to_vec();
    database.resize(4096, 0);
    std::fs::write(dir.join("Other.ktable"), database).unwrap();
    let board = container::Format { media_type: "application/vnd.kition.board+zip", name: "kition.board", kit: "kit.board", ..container::KTABLE };
    let theirs = container::Container {
        meta: container::Meta { kdm: 1, schema_version: 1, doc_id: "0193a5c4-0000-7000-8000-000000000001".into(), ..Default::default() },
        content: b"{}".to_vec(),
        extra: Vec::new(),
    };
    std::fs::write(dir.join("Board.ktable"), board.write(&theirs).unwrap()).unwrap();
    for name in ["Text", "Other", "Board"] {
        let copy = format!("{name}Copy.ktable");
        for refused in
            [kit.identity(&format!("{name}.ktable"), LIMIT).await.unwrap_err(), kit.fork(&format!("{name}.ktable"), &copy, LIMIT).await.unwrap_err()]
        {
            assert_eq!(refused.reason(), Some("unsupported_format"), "{name}: {refused}: {}", detail(&refused));
        }
        assert!(!dir.join(&copy).exists());
    }
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}
