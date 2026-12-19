//! Relaying a `.ktable` file's KDM state to another copy of the same document on the same line
//! of changes, as the editor's page and drafts do: `kdm_state_version`,
//! `export_kdm_state_changes(since)`, and `import_kdm_state_changes(changes)`, taken in order.

use kition_kdm::{Origin, Version};
use kition_table_file::{CreateOptions, FieldSpec, TableChange, TableFile, TableSpec, ViewSpec};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

/// A new handle (its own KDM state actor, no undo history) on the document `changes` holds.
fn join(changes: &[u8]) -> TableFile {
    let mut file = ok(TableFile::create_from_kdm_state_in_memory(changes));
    file.set_origin(Origin::person("user:test"));
    file
}

/// One document in two copies, `here` and `there`, each held by its own handle (its own KDM state
/// actor) on the same line of changes, with a table "Tasks" (Title, Status) and one record.
/// Answers the table and record ids, which the copies share.
fn two_copies() -> (TableFile, TableFile, i64, i64) {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "Shared".into(), ..CreateOptions::default() }));
    file.set_origin(Origin::person("user:test"));
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![FieldSpec { primary: true, ..field("Title", "text") }, field("Status", "text")],
        ..TableSpec::default()
    }));
    let record = ok(file.create_record(table.id, &values(json!({ "title": "Write" }))));
    let everything = ok(file.export_kdm_state_changes(&Version::empty()));
    (join(&everything), join(&everything), table.id, record.id)
}

/// Sends everything `from` has that `to` lacks, as the relay does.
fn send(from: &TableFile, to: &mut TableFile) -> TableChange {
    let since = to.kdm_state_version();
    let changes = ok(from.export_kdm_state_changes(&since));
    ok(to.import_kdm_state_changes(&changes)).change
}

fn field_titles(file: &TableFile, table_id: i64) -> Vec<String> {
    let mut titles: Vec<String> = ok(file.list_fields(table_id)).into_iter().map(|field| field.title).collect();
    titles.sort();
    titles
}

fn view_titles(file: &TableFile, table_id: i64) -> Vec<String> {
    let mut titles: Vec<String> = ok(file.get_table(table_id)).views.into_iter().map(|view| view.title).collect();
    titles.sort();
    titles
}

/// Every record's row key and values, by row key: integer ids are each file's own.
fn records(file: &TableFile, table_id: i64) -> Vec<(String, Map<String, Value>)> {
    let mut rows: Vec<(String, Map<String, Value>)> =
        ok(file.list_records(table_id)).into_iter().map(|record| (record.row_key, record.values)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

#[test]
fn an_import_is_not_an_undo_step() {
    let (mut here, mut there, table_id, record_id) = two_copies();

    ok(here.update_record(table_id, record_id, &values(json!({ "status": "mine" })), None));
    send(&here, &mut there);
    ok(there.update_record(table_id, record_id, &values(json!({ "title": "Theirs" })), None));
    send(&there, &mut here);
    let record = ok(here.get_record(table_id, record_id));
    assert_eq!(record.values.get("title"), Some(&json!("Theirs")));

    // Undo reverts the person's own last edit, not the import that came after it.
    let (done, _) = ok(here.undo());
    assert!(done);
    let record = ok(here.get_record(table_id, record_id));
    assert_ne!(record.values.get("status"), Some(&json!("mine")), "the own edit is undone");
    assert_eq!(record.values.get("title"), Some(&json!("Theirs")), "the imported edit stays");
    // The import was no undo step of its own: nothing is left to undo.
    assert!(!here.can_undo());
    let (done, _) = ok(here.undo());
    assert!(!done);
    assert_eq!(ok(here.get_record(table_id, record_id)).values.get("title"), Some(&json!("Theirs")));
}

#[test]
fn export_since_a_version_holds_only_newer_changes() {
    let (mut here, mut there, table_id, record_id) = two_copies();
    let before = here.kdm_state_version();
    let everything_before = ok(here.export_kdm_state_changes(&Version::empty()));

    // Nothing is newer than the current version.
    let nothing = ok(here.export_kdm_state_changes(&before));
    assert_eq!(ok(there.import_kdm_state_changes(&nothing)).change, TableChange::default(), "an export from the current version changes nothing");

    ok(here.update_record(table_id, record_id, &values(json!({ "status": "newer" })), None));
    let newer = ok(here.export_kdm_state_changes(&before));
    let everything = ok(here.export_kdm_state_changes(&Version::empty()));
    assert!(newer.len() < everything.len(), "the export since `before` is not the whole history ({} vs {} bytes)", newer.len(), everything.len());
    assert!(everything.len() > everything_before.len());

    // `there` is at `before`: the newer changes alone bring it up to date.
    assert_eq!(there.kdm_state_version(), before);
    let imported = ok(there.import_kdm_state_changes(&newer));
    assert!(imported.change.records_upserted.iter().any(|(table, _)| *table == table_id), "{imported:?}");
    assert_eq!(ok(there.get_record(table_id, record_id)).values.get("status"), Some(&json!("newer")));
    assert_eq!(there.kdm_state_version(), here.kdm_state_version());

    // Importing the same changes again is harmless and changes nothing.
    assert_eq!(ok(there.import_kdm_state_changes(&newer)).change, TableChange::default());
}

#[test]
fn changes_of_another_document_are_refused() {
    let (here, _, _, _) = two_copies();
    let mut stranger = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let before = stranger.kdm_state_version();
    let changes = ok(here.export_kdm_state_changes(&Version::empty()));
    assert!(stranger.import_kdm_state_changes(&changes).is_err());
    assert!(stranger.import_kdm_state_changes(b"not a kdm export").is_err());
    assert_eq!(stranger.kdm_state_version(), before, "nothing was imported");
}

#[test]
fn a_file_created_from_an_export_is_the_same_document() {
    let (mut here, _, table_id, record_id) = two_copies();
    ok(here.create_field(table_id, &field("Owner", "text")));
    ok(here.create_view(table_id, &ViewSpec { title: "Board".into(), view_type: "kanban".into(), config: Value::Null }));
    ok(here.update_record(table_id, record_id, &values(json!({ "status": "shared" })), None));

    let everything = ok(here.export_kdm_state_changes(&Version::empty()));
    let mut joined = ok(TableFile::create_from_kdm_state_in_memory(&everything));
    joined.set_origin(Origin::person("user:joiner"));

    assert_eq!(joined.kdm_state().doc_id(), here.kdm_state().doc_id());
    assert_eq!(ok(joined.document_id()), joined.kdm_state().doc_id().to_string());
    assert_eq!(joined.kdm_state_version(), here.kdm_state_version());
    assert_eq!(ok(joined.kdm_state().state_hash()), ok(here.kdm_state().state_hash()));
    let joined_table = ok(joined.list_tables()).remove(0);
    assert_eq!(joined_table.title, "Tasks");
    assert_eq!(field_titles(&joined, joined_table.id), field_titles(&here, table_id));
    assert_eq!(view_titles(&joined, joined_table.id), view_titles(&here, table_id));
    assert_eq!(records(&joined, joined_table.id), records(&here, table_id));
    assert!(!joined.can_undo(), "the created content is no undo step");

    // From then on the two exchange changes like any two copies.
    let joined_record = ok(joined.list_records(joined_table.id)).remove(0);
    ok(joined.update_record(joined_table.id, joined_record.id, &values(json!({ "title": "From the joiner" })), None));
    send(&joined, &mut here);
    ok(here.create_record(table_id, &values(json!({ "title": "From here" }))));
    send(&here, &mut joined);
    assert_eq!(ok(joined.kdm_state().state_hash()), ok(here.kdm_state().state_hash()));
    assert_eq!(records(&joined, joined_table.id), records(&here, table_id));

    // Saved: the created document's file opens as the same document.
    let reopened = ok(TableFile::open_bytes(&ok(joined.content_bytes())));
    assert_eq!(reopened.kdm_state().doc_id(), here.kdm_state().doc_id());
    assert_eq!(records(&reopened, joined_table.id), records(&here, table_id));
}

#[test]
fn creating_from_an_export_refuses_bad_bytes() {
    assert!(TableFile::create_from_kdm_state_in_memory(b"not a kdm export").is_err());
}
