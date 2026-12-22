//! Behavior of the `.ktable` format, ported from the legacy suite. Files written before the
//! schema freeze are not read (no migration).

use kition_table_file::container::{self, Container};
use kition_table_file::{
    CreateOptions, FieldPatch, FieldSpec, FilterRule, FilterTree, FilterTreeChild, Record, SCHEMA_VERSION, TableFile, TableFileError, TablePatch,
    TableSpec, ViewFieldPatch, ViewPatch, ViewSort, ViewSpec,
};
use serde_json::{Map, Value, json};

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap_or_else(|err| panic!("tempdir: {err}"))
}

fn create() -> TableFile {
    TableFile::create_in_memory(&CreateOptions { title: "Test".into(), ..Default::default() }).unwrap_or_else(|err| panic!("create: {err}"))
}

fn ok<T>(result: kition_table_file::Result<T>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn field(name: &str, field_type: &str) -> FieldSpec {
    FieldSpec { name: name.into(), title: name.into(), field_type: field_type.into(), ..Default::default() }
}

fn primary(name: &str) -> FieldSpec {
    FieldSpec { primary: true, required: true, ..field(name, "text") }
}

/// The document saved and opened again.
fn reopen(file: &TableFile) -> TableFile {
    ok(TableFile::open_bytes(&ok(file.content_bytes())))
}

/// The bytes of an SQLite database (what an earlier build wrote): its header, then the text of
/// `schema` as the database's first page holds it, the page padded to its 4,096 bytes.
fn sqlite_database(schema: &str) -> Vec<u8> {
    let mut bytes = b"SQLite format 3\0".to_vec();
    // Page size 4,096 (big-endian), file format versions 1, no reserved bytes.
    bytes.extend_from_slice(&[0x10, 0x00, 0x01, 0x01, 0x00, 0x40, 0x20, 0x20]);
    bytes.resize(100, 0);
    bytes.extend_from_slice(schema.as_bytes());
    bytes.resize(4096, 0);
    bytes
}

/// The refusal `bytes` get, which must be [`TableFileError::Invalid`] naming `code` first.
fn refused_with(bytes: &[u8], code: &str) {
    match TableFile::open_bytes(bytes) {
        Err(TableFileError::Invalid(message)) => assert!(message.starts_with(&format!("{code}: ")), "{code}: {message}"),
        other => panic!("{code}: {other:?}"),
    }
}

#[test]
fn create_initializes_metadata_and_schema() {
    let file = ok(TableFile::create_in_memory(&CreateOptions {
        title: "Topics".into(),
        document_id: "doc_test".into(),
        description: "Ideas".into(),
        created_at: Some(1_778_574_600_000),
        ..Default::default()
    }));
    let info = ok(file.info());
    assert_eq!(info.document_id, "doc_test");
    assert_eq!(info.title, "Topics");
    assert_eq!(info.format, "kition.table");
    assert_eq!(info.format_version, 1);
    assert_eq!(info.schema_version, SCHEMA_VERSION);
    assert_eq!(info.created_at, 1_778_574_600_000);
}

#[test]
fn reopen_preserves_document() {
    let file = create();
    let id = ok(file.info()).document_id;
    let reopened = reopen(&file);
    assert_eq!(ok(reopened.info()).document_id, id);
}

/// A file of a newer container (`formatVersion`) or of content of a newer schema is refused as
/// too new.
#[test]
fn open_rejects_a_newer_file() {
    let file = create();
    let bytes = ok(file.content_bytes());
    let mut parts = container::read(&bytes).unwrap_or_else(|err| panic!("{err}"));
    let content = String::from_utf8(parts.content.clone()).unwrap_or_else(|err| panic!("{err}"));
    assert!(content.contains("\"schemaVersion\":1,"), "{content}");
    parts.content = content.replacen("\"schemaVersion\":1,", "\"schemaVersion\":999,", 1).into_bytes();
    refused_with(&container::write(&parts).unwrap_or_else(|err| panic!("{err}")), "too-new");
    // `formatVersion` 2: the bytes of `meta.json` say so (the writer always writes 1). The same
    // file with its own `meta.json` opens.
    assert_eq!(ok(TableFile::open_bytes(&zip_with_meta(&bytes, str::to_owned))).kdm_state().doc_id(), file.kdm_state().doc_id());
    let newer = zip_with_meta(&bytes, |meta| meta.replacen("\"formatVersion\": 1", "\"formatVersion\": 2", 1));
    assert_ne!(newer, zip_with_meta(&bytes, str::to_owned));
    refused_with(&newer, "too-new");
}

/// A host's snapshot (the content with its `version`) in a file's place is refused as damaged, whole
/// or with a list naming a deleted object (kition-sdk data model 7.4, C10 and C13), also where a host
/// reads the document a file carries or forks it. A file's own content that names one is refused too.
#[test]
fn a_file_holding_a_hosts_snapshot_is_refused() {
    let file = create();
    let bytes = ok(file.content_bytes());
    let parts = container::read(&bytes).unwrap_or_else(|err| panic!("{err}"));
    let with_content = |content: Vec<u8>| container::write(&Container { content, ..parts.clone() }).unwrap_or_else(|err| panic!("{err}"));
    let snapshot = file.kdm_state().snapshot().unwrap_or_else(|err| panic!("{err}"));
    let text = String::from_utf8(snapshot.clone()).unwrap_or_else(|err| panic!("{err}"));
    assert!(text.contains("\"version\":{\"lineage\":"), "a snapshot holds its version: {text}");
    // The version last, as a file written by hand may have it: the keys' order says nothing (C15).
    let mut reordered: Map<String, Value> = serde_json::from_str(&text).unwrap_or_else(|err| panic!("{err}"));
    let version = reordered.remove("version").unwrap_or_default();
    reordered.insert("version".into(), version);
    let reordered = serde_json::to_vec(&reordered).unwrap_or_else(|err| panic!("{err}"));
    // The same state naming an object it does not hold: a snapshot may, a file never.
    let dangling = |text: &str| {
        let changed = text.replacen("\"title\":\"Test\"", "\"tables\":[\"0000000000000000000001\"],\"title\":\"Test\"", 1);
        assert_ne!(changed, text);
        changed.into_bytes()
    };
    let content = String::from_utf8(parts.content.clone()).unwrap_or_else(|err| panic!("{err}"));
    for held in [snapshot.clone(), reordered, dangling(&text), dangling(&content)] {
        let bytes = with_content(held);
        refused_with(&bytes, "damaged");
        assert!(kition_table_file::identity::embedded_kdm_state(&bytes).is_err(), "file.identity");
        assert!(kition_table_file::identity::replace_kdm_state(&bytes, &snapshot).is_err(), "file.fork");
    }
    // The file's own content opens, and a fork takes a host's snapshot as what it writes.
    assert_eq!(ok(TableFile::open_bytes(&with_content(parts.content.clone()))).kdm_state().doc_id(), file.kdm_state().doc_id());
    let forked = ok(kition_table_file::identity::replace_kdm_state(&bytes, &snapshot));
    assert_eq!(ok(TableFile::open_bytes(&forked)).kdm_state().doc_id(), file.kdm_state().doc_id());
}

/// `bytes` (a `.ktable` file) with its `meta.json` text (as the container writes it) changed by
/// `change`, written again with every entry stored (no compressor needed).
fn zip_with_meta(bytes: &[u8], change: impl Fn(&str) -> String) -> Vec<u8> {
    let parts = container::read(bytes).unwrap_or_else(|err| panic!("{err}"));
    let meta = serde_json::to_string_pretty(&parts.meta).unwrap_or_else(|err| panic!("{err}"));
    let changed = change(&meta);
    stored_zip(&[("mimetype", container::MIME.as_bytes()), ("meta.json", changed.as_bytes()), ("content.json", &parts.content)])
}

/// A ZIP of `entries`, each stored (no compression), with the fixed date.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let header = |signature: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&signature.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&0x21u16.to_le_bytes());
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            if central {
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u16.to_le_bytes());
                h.extend_from_slice(&0u32.to_le_bytes());
                h.extend_from_slice(&offset.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(header(0x0403_4b50, false));
        out.extend_from_slice(data);
        central.extend(header(0x0201_4b50, true));
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A file of another format (another kit's container, a `meta.json` naming another format or
/// kit, content of another kit's schema) is refused, and so is a file whose `meta.json` names
/// another document than its content.
#[test]
fn open_rejects_a_foreign_format() {
    let file = create();
    let bytes = ok(file.content_bytes());
    let parts = container::read(&bytes).unwrap_or_else(|err| panic!("{err}"));
    let board = container::Format { media_type: "application/vnd.kition.board+zip", name: "kition.board", kit: "kit.board", ..container::KTABLE };
    refused_with(&board.write(&parts).unwrap_or_else(|err| panic!("{err}")), "not-a-table");
    let own = zip_with_meta(&bytes, str::to_owned);
    let other_format = zip_with_meta(&bytes, |meta| meta.replacen("\"kition.table\"", "\"kition.other\"", 1));
    let other_kit = zip_with_meta(&bytes, |meta| meta.replacen("\"kit.table\"", "\"kit.other\"", 1));
    assert!(own != other_format && own != other_kit);
    refused_with(&other_format, "not-a-table");
    refused_with(&other_kit, "damaged");
    let content = String::from_utf8(parts.content.clone()).unwrap_or_else(|err| panic!("{err}"));
    let other_kit = Container { content: content.replacen("\"kit\":\"kit.table\"", "\"kit\":\"kit.board\"", 1).into_bytes(), ..parts.clone() };
    assert_ne!(other_kit.content, parts.content);
    refused_with(&container::write(&other_kit).unwrap_or_else(|err| panic!("{err}")), "not-a-table");
    let mut other_document = parts.clone();
    other_document.meta.doc_id = "00000000-0000-4000-8000-000000000000".into();
    refused_with(&container::write(&other_document).unwrap_or_else(|err| panic!("{err}")), "damaged");
    let mut damaged = bytes.clone();
    damaged.truncate(bytes.len() / 2);
    assert!(matches!(TableFile::open_bytes(&damaged), Err(TableFileError::Invalid(_))));
}

/// No migration: a file written before the schema freeze (an older relational schema without a
/// KDM state, or schema version 4 with its KDM state of the old shape) is refused and left as it was.
#[test]
fn files_from_before_the_schema_freeze_are_refused_untouched() {
    let dir = temp();
    let mut paths = Vec::new();
    for (name, version) in [("relational.ktable", "1"), ("kdm.ktable", "4")] {
        let path = dir.path().join(name);
        {
            std::fs::write(&path, sqlite_database(&format!(
                "CREATE TABLE kition_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO kition_meta VALUES ('format','kition-table'),('format_version','1'),('schema_version','{version}'),
                   ('documentId','doc_legacy'),('createdAt','2026-10-09T03:57:06.334767Z'),('updatedAt','2026-10-09T03:57:06Z');
                 CREATE TABLE kition_documents (id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
                   icon TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT '', meta_json TEXT NOT NULL DEFAULT '{{}}',
                   createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL, deleted_at TEXT);
                 INSERT INTO kition_documents (id, title, createdAt, updatedAt) VALUES ('doc_legacy','Old','2026-10-09T03:57:06Z','2026-10-09T03:57:06Z');"
            )))
            .unwrap_or_else(|err| panic!("{err}"));
        }
        paths.push(path);
    }
    for path in &paths {
        let before = std::fs::read(path).unwrap_or_else(|err| panic!("{err}"));
        let refused = TableFile::open_bytes(&before);
        assert!(matches!(refused, Err(TableFileError::Invalid(_))), "{}: {refused:?}", path.display());
        refused_with(&before, "not-a-table");
        assert_eq!(std::fs::read(path).unwrap_or_else(|err| panic!("{err}")), before, "{} is left as it was", path.display());
    }
}

/// The name reuse the legacy-file test asserted (restored after 6c3e76d removed that test with the
/// migration): a deleted table's name can be taken again, and two live tables never share one.
#[test]
fn a_deleted_tables_name_can_be_reused_and_two_live_tables_still_collide() {
    let mut file = create();
    let gone = ok(file.create_table(&TableSpec { name: "reused".into(), title: "Gone".into(), ..Default::default() }));
    assert_eq!(gone.name, "reused");
    ok(file.delete_table(gone.id));
    // The deleted table's name can be reused; a second live table gets another.
    let reused = ok(file.create_table(&TableSpec { name: "reused".into(), title: "T".into(), ..Default::default() }));
    assert_eq!(reused.name, "reused");
    let other = ok(file.create_table(&TableSpec { name: "reused".into(), title: "T".into(), ..Default::default() }));
    assert_ne!(other.name, "reused");
}

#[test]
fn create_table_with_defaults_and_custom_schema() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { title: "Untitled table".into(), ..Default::default() }));
    assert_eq!(table.name, "untitled_table");
    assert_eq!(table.order, 1);
    assert_eq!(table.fields.len(), 1);
    assert!(table.fields[0].is_primary && table.fields[0].required);
    assert_eq!(table.fields[0].name, "title");
    assert_eq!(table.primary_field_id, Some(table.fields[0].id));
    assert_eq!(table.views.len(), 1);
    assert_eq!((table.views[0].title.as_str(), table.views[0].view_type.as_str()), ("All", "grid"));
    assert!(table.created_at > 1_700_000_000_000);

    let second = ok(file.create_table(&TableSpec {
        title: "Untitled table".into(),
        fields: vec![field("Name", "text"), field("Score", "number")],
        views: vec![ViewSpec { title: "Board".into(), view_type: "kanban".into(), config: json!({"group": 1}) }],
        meta: json!({"color": "red"}),
        ..Default::default()
    }));
    assert_eq!(second.name, "untitled_table_2");
    assert!(second.fields[0].is_primary, "first field becomes primary when none is marked");
    assert_eq!(second.views[0].config, values(json!({"group": 1})));
    assert_eq!(second.meta, values(json!({"color": "red"})));
    assert_eq!(ok(file.list_tables()).len(), 2);

    let bad = file.create_table(&TableSpec { fields: vec![field("x", "nope")], ..Default::default() });
    assert!(matches!(bad, Err(TableFileError::Invalid(_))));
}

#[test]
fn record_crud_validation_and_history() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![primary("title"), field("status", "singleSelect")],
        ..Default::default()
    }));
    assert!(matches!(file.create_record(table.id, &values(json!({"status": "x"}))), Err(TableFileError::Invalid(_))));
    let record = ok(file.create_record(table.id, &values(json!({"title": "Write", "status": "todo", "ghost": 1}))));
    assert_eq!(record.values, values(json!({"title": "Write", "status": "todo"})));
    assert_eq!(record.row_key.len(), 22, "a record id is a UUID v7 in the KDM's compact form");
    assert_eq!(record.order, 1);

    let updated = ok(file.update_record(table.id, record.id, &values(json!({"status": "done"})), Some(5)));
    assert_eq!(updated.values["status"], "done");
    assert_eq!(updated.values["title"], "Write");
    // Positions follow the record list: `order` moves the record before the first other record
    // at that position or later, so the only record keeps its place.
    assert_eq!(updated.order, 1);
    assert!(matches!(file.update_record(table.id, record.id, &values(json!({"title": " "})), None), Err(TableFileError::Invalid(_))));

    let (history, total) = ok(file.list_record_history(table.id, record.id, 0, 0));
    assert_eq!(total, 2);
    assert_eq!(history[0].action, "update");
    assert_eq!(history[0].before, json!("todo"));
    assert_eq!(history[0].after, json!("done"));
    assert_eq!(history[1].action, "create");

    ok(file.delete_record(table.id, record.id));
    assert!(matches!(file.get_record(table.id, record.id), Err(TableFileError::NotFound)));
    assert!(matches!(file.delete_record(table.id, record.id), Err(TableFileError::NotFound)));
    let (history, total) = ok(file.list_record_history(table.id, record.id, 1, 0));
    assert_eq!((history.len(), total), (1, 3));
    assert_eq!(history[0].action, "delete");

    let kept = ok(file.create_record(table.id, &values(json!({"title": "Persist"}))));
    let reopened = reopen(&file);
    let records: Vec<Record> = ok(reopened.list_records(table.id));
    // Integer ids are given in document order when a file opens (the deleted record has none).
    assert_eq!(records.iter().map(|r| r.row_key.clone()).collect::<Vec<_>>(), vec![kept.row_key.clone()]);
    assert_eq!(ok(reopened.count_records(table.id)), 1);
}

#[test]
fn keyset_pagination_on_position() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec::default()));
    for title in ["a", "b", "c"] {
        ok(file.create_record(table.id, &values(json!({"title": title}))));
    }
    let page = ok(file.list_records_page(table.id, 2, 1));
    assert_eq!(page.iter().map(|r| r.values["title"].clone()).collect::<Vec<_>>(), vec![json!("b"), json!("c")]);
}

#[test]
fn update_and_delete_schema() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name"), field("notes", "longText")], ..Default::default() }));
    let notes = table.fields[1].clone();

    let renamed = ok(file.update_table(
        table.id,
        &TablePatch {
            title: Some("  Renamed ".into()),
            description: Some("d".into()),
            meta: Some(json!({"k": 1})),
            primary_field_id: Some(notes.id),
        },
    ));
    assert_eq!(renamed.title, "Renamed");
    assert_eq!(renamed.primary_field_id, Some(notes.id));
    assert!(renamed.fields.iter().find(|f| f.id == notes.id).is_some_and(|f| f.is_primary));
    assert!(matches!(file.update_table(table.id, &TablePatch { primary_field_id: Some(9999), ..Default::default() }), Err(TableFileError::NotFound)));

    let formula = ok(file.update_field(
        table.id,
        table.fields[0].id,
        &FieldPatch { field_type: Some("formula".into()), formula: Some("1+1".into()), ..Default::default() },
    ));
    assert!(formula.readonly);
    assert!(matches!(
        file.update_field(table.id, notes.id, &FieldPatch { is_primary: Some(false), ..Default::default() }),
        Err(TableFileError::Invalid(_))
    ));
    assert!(matches!(
        file.update_field(table.id, notes.id, &FieldPatch { field_type: Some("bogus".into()), ..Default::default() }),
        Err(TableFileError::Invalid(_))
    ));
    assert!(matches!(file.delete_field(table.id, notes.id), Err(TableFileError::Invalid(_))));
    ok(file.delete_field(table.id, table.fields[0].id));
    assert_eq!(ok(file.get_table(table.id)).fields.len(), 1);

    let view = table.views[0].clone();
    let changed = ok(file.update_view(
        table.id,
        view.id,
        &ViewPatch { title: Some("Grid".into()), view_type: Some("gallery".into()), config: Some(json!("{\"a\":1}")) },
    ));
    assert_eq!((changed.title.as_str(), changed.view_type.as_str()), ("Grid", "gallery"));
    assert_eq!(changed.config, values(json!({"a": 1})));
    assert!(matches!(
        file.update_view(table.id, view.id, &ViewPatch { view_type: Some("pie".into()), ..Default::default() }),
        Err(TableFileError::Invalid(_))
    ));
    ok(file.delete_view(table.id, view.id));
    assert!(matches!(file.delete_view(table.id, view.id), Err(TableFileError::NotFound)));

    ok(file.delete_table(table.id));
    assert!(matches!(file.get_table(table.id), Err(TableFileError::NotFound)));
    assert!(ok(file.list_tables()).is_empty());
}

#[test]
fn update_view_with_the_config_it_reads_writes_nothing() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name")], ..Default::default() }));
    let view = ok(file.create_view(table.id, &ViewSpec::default()));
    assert_eq!(view.config, Map::new(), "a view without a config reads as {{}}");
    let version = file.kdm_state_version();
    let undoable = file.can_undo();

    // What an editor that only opened the view sends back: what it read, or nothing.
    for config in [json!({}), json!("{}"), json!(view.config.clone())] {
        let same =
            ok(file.update_view(table.id, view.id, &ViewPatch { title: Some(view.title.clone()), config: Some(config), ..Default::default() }));
        assert_eq!(same.config, Map::new());
        assert_eq!(file.kdm_state_version(), version, "no change is written");
        assert_eq!(file.can_undo(), undoable);
    }

    // A real change still writes.
    let changed = ok(file.update_view(table.id, view.id, &ViewPatch { config: Some(json!({ "rowHeight": "tall" })), ..Default::default() }));
    assert_eq!(changed.config, values(json!({ "rowHeight": "tall" })));
    assert_ne!(file.kdm_state_version(), version);
}

#[test]
fn create_field_at_order_and_duplicate() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("a"), field("b", "text"), field("c", "text")], ..Default::default() }));
    let inserted = ok(file.create_field(table.id, &FieldSpec { order: Some(2), ..field("x", "number") }));
    assert_eq!(inserted.order, 2);
    let names: Vec<String> = ok(file.list_fields(table.id)).into_iter().map(|f| f.name).collect();
    assert_eq!(names, ["a", "x", "b", "c"]);

    let copy = ok(file.duplicate_field(table.id, table.fields[0].id));
    assert_eq!(copy.title, "a copy");
    assert_eq!(copy.name, "a_copy");
    assert!(!copy.is_primary);
    let names: Vec<String> = ok(file.list_fields(table.id)).into_iter().map(|f| f.name).collect();
    assert_eq!(names, ["a", "a_copy", "x", "b", "c"]);
}

struct Linked {
    file: TableFile,
    tasks: i64,
    link: i64,
    projects: Vec<Record>,
}

fn linked() -> Linked {
    let mut file = create();
    let projects = ok(file.create_table(&TableSpec {
        title: "Projects".into(),
        fields: vec![primary("name"), field("budget", "number")],
        ..Default::default()
    }));
    let tasks = ok(file.create_table(&TableSpec { title: "Tasks".into(), fields: vec![primary("title")], ..Default::default() }));
    let link = ok(file.create_field(
        tasks.id,
        &FieldSpec { options: json!({"targetTable": projects.id, "allowMultiple": true}), ..field("project", "linkToRecord") },
    ));
    ok(file.create_field(
        tasks.id,
        &FieldSpec {
            options: json!({"linkField": link.id, "targetField": projects.fields[0].id, "multiValueMode": "concatenate"}),
            ..field("project_name", "lookup")
        },
    ));
    ok(file.create_field(
        tasks.id,
        &FieldSpec {
            options: json!({"linkField": link.id, "targetField": projects.fields[1].id, "aggregation": "sum"}),
            ..field("budget_sum", "rollup")
        },
    ));
    let records = vec![
        ok(file.create_record(projects.id, &values(json!({"name": "Alpha", "budget": 100.0})))),
        ok(file.create_record(projects.id, &values(json!({"name": "Beta", "budget": 250})))),
    ];
    Linked { file, tasks: tasks.id, link: link.id, projects: records }
}

#[test]
fn links_lookups_and_rollups() {
    let Linked { mut file, tasks, link, projects } = linked();
    let task = ok(file.create_record(tasks, &values(json!({"title": "Build"}))));
    assert_eq!(task.values.get("budget_sum"), Some(&json!(0)));
    assert_eq!(task.values.get("project_name"), Some(&json!("")));

    let keys = vec![projects[0].row_key.clone(), projects[1].row_key.clone(), projects[0].row_key.clone()];
    let refs = ok(file.replace_record_links(tasks, task.id, link, &keys));
    assert_eq!(refs.iter().map(|r| r.display.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta"]);
    let record = ok(file.get_record(tasks, task.id));
    assert_eq!(record.values["project_name"], "Alpha, Beta");
    assert_eq!(record.values["budget_sum"], json!(350));
    assert_eq!(record.values["project"][1]["display"], "Beta");
    assert_eq!(ok(file.list_record_links(tasks, task.id, link)).len(), 2);

    ok(file.delete_record_links(tasks, task.id, link, &[projects[0].row_key.clone()]));
    let record = ok(file.get_record(tasks, task.id));
    assert_eq!(record.values["project_name"], "Beta");
    assert_eq!(record.values["budget_sum"], json!(250));

    let candidates = ok(file.list_link_candidates(link, "alp", 0));
    assert_eq!(candidates.iter().map(|c| c.display.as_str()).collect::<Vec<_>>(), ["Alpha"]);
    assert_eq!(ok(file.list_link_candidates(link, "", 1)).len(), 1);

    // Deleting a linked record refreshes the records that pointed at it.
    let projects_table = projects[1].table_id;
    ok(file.delete_record(projects_table, projects[1].id));
    let record = ok(file.get_record(tasks, task.id));
    assert_eq!(record.values["budget_sum"], json!(0));
    assert_eq!(record.values["project_name"], "");

    assert!(file.replace_record_links(tasks, task.id, link, &["missing".into()]).is_err());
}

#[test]
fn single_link_fields_reject_multiple_targets() {
    let Linked { mut file, tasks, projects, .. } = linked();
    let single = ok(file.create_field(
        tasks,
        &FieldSpec { options: json!({"targetTable": projects[0].table_id, "allowMultiple": false}), ..field("owner", "linkToRecord") },
    ));
    let task = ok(file.create_record(tasks, &values(json!({"title": "T"}))));
    let keys = vec![projects[0].row_key.clone(), projects[1].row_key.clone()];
    assert!(matches!(file.replace_record_links(tasks, task.id, single.id, &keys), Err(TableFileError::Invalid(_))));
}

#[test]
fn formulas_evaluate_on_write() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec {
        fields: vec![
            primary("name"),
            field("qty", "number"),
            field("price", "number"),
            FieldSpec { formula: "{qty} * {price}".into(), ..field("total", "formula") },
            FieldSpec { formula: "upper({name}) + ' x' + {qty}".into(), ..field("label", "formula") },
            FieldSpec { formula: "{qty} / 0".into(), ..field("broken", "formula") },
        ],
        ..Default::default()
    }));
    let record = ok(file.create_record(table.id, &values(json!({"name": "pen", "qty": 3, "price": 1.5}))));
    assert_eq!(record.values["total"], json!(4.5));
    assert_eq!(record.values["label"], "PEN x3");
    assert_eq!(record.values["broken"], "#ERROR: division by zero");
    let record = ok(file.update_record(table.id, record.id, &values(json!({"qty": 4})), None));
    assert_eq!(record.values["total"], json!(6));
}

#[test]
fn bulk_delete_and_copy() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec::default()));
    let records: Vec<Record> = ["a", "b", "c"].into_iter().map(|title| ok(file.create_record(table.id, &values(json!({"title": title}))))).collect();

    let copied = ok(file.bulk_copy_records(table.id, &[records[2].row_key.clone(), records[0].row_key.clone()], 2));
    assert_eq!(copied.copied_count, 2);
    let order: Vec<Value> = ok(file.list_records(table.id)).into_iter().map(|r| r.values["title"].clone()).collect();
    assert_eq!(order, [json!("a"), json!("c"), json!("a"), json!("b"), json!("c")]);
    let appended = ok(file.bulk_copy_records(table.id, &[records[1].row_key.clone()], 0));
    let last = ok(file.list_records(table.id)).pop();
    assert_eq!(last.map(|r| r.row_key), appended.new_row_keys.first().cloned());

    let deleted = ok(file.bulk_delete_records(table.id, &[records[0].row_key.clone(), " ".into(), "nope".into()]));
    assert_eq!(deleted.deleted_count, 1);
    assert_eq!(deleted.missing_keys, ["nope"]);
    assert_eq!(ok(file.bulk_delete_records(table.id, &[])).deleted_count, 0);
    assert!(file.bulk_delete_records(0, &["x".into()]).is_err());
}

#[test]
fn view_configuration() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name"), field("n", "number")], ..Default::default() }));
    let view = table.views[0].id;
    let name = table.fields[0].id;
    let n = table.fields[1].id;

    assert_eq!(ok(file.load_filter_tree(view)), None);
    let tree = FilterTree {
        conjunction: "OR".into(),
        children: vec![
            FilterTreeChild { group: None, condition: Some(FilterRule { field_id: name, operator: "contains".into(), value: json!("a") }) },
            FilterTreeChild {
                group: Some(Box::new(FilterTree {
                    conjunction: "and".into(),
                    children: vec![FilterTreeChild {
                        group: None,
                        condition: Some(FilterRule { field_id: n, operator: "isGreater".into(), value: json!(3) }),
                    }],
                })),
                condition: None,
            },
        ],
    };
    ok(file.save_filter_tree(view, Some(&tree)));
    let loaded = ok(file.load_filter_tree(view)).unwrap_or_default();
    assert_eq!(loaded.conjunction, "or");
    assert_eq!(loaded.children.len(), 2);
    assert_eq!(loaded.children[1].group.as_ref().map(|g| g.children.len()), Some(1));
    ok(file.save_filter_tree(view, None));
    assert_eq!(ok(file.load_filter_tree(view)), None);
    let invalid = FilterTree { conjunction: "and".into(), children: vec![FilterTreeChild::default()] };
    assert!(matches!(file.save_filter_tree(view, Some(&invalid)), Err(TableFileError::InvalidFilterTree(_))));
    // An operator is one of the plain words: another is refused, naming the words it takes.
    let alias = FilterTree {
        conjunction: "and".into(),
        children: vec![FilterTreeChild { group: None, condition: Some(FilterRule { field_id: n, operator: "gt".into(), value: json!(3) }) }],
    };
    match file.save_filter_tree(view, Some(&alias)) {
        Err(TableFileError::InvalidFilterTree(message)) => assert!(message.contains("\"gt\"") && message.contains("isGreater"), "{message}"),
        other => panic!("an unknown operator is refused: {other:?}"),
    }

    ok(file.replace_view_sorts(
        view,
        &[ViewSort { field_id: n, direction: "DESCENDING".into() }, ViewSort { field_id: name, direction: String::new() }],
    ));
    let sorts = ok(file.list_view_sorts(view));
    assert_eq!(sorts.iter().map(|s| s.direction.as_str()).collect::<Vec<_>>(), ["descending", "ascending"]);
    assert!(file.replace_view_sorts(view, &[ViewSort { field_id: n, direction: "up".into() }]).is_err());
    assert!(file.replace_view_groups(view, &[ViewSort { field_id: 0, direction: "ascending".into() }]).is_err());
    ok(file.replace_view_groups(view, &[ViewSort { field_id: name, direction: "ascending".into() }]));
    assert_eq!(ok(file.list_view_groups(view)).len(), 1);
    assert!(matches!(file.list_view_sorts(9999), Err(TableFileError::NotFound)));

    let created = ok(file.upsert_view_field(view, n, &ViewFieldPatch { width: Some(10), ..Default::default() }));
    assert_eq!((created.width, created.visible), (40, true));
    let updated = ok(file.upsert_view_field(view, n, &ViewFieldPatch { visible: Some(false), width: Some(5000), ..Default::default() }));
    assert_eq!((updated.width, updated.visible), (1200, false));
    assert_eq!(ok(file.list_view_fields(view)).len(), 1);
    assert!(matches!(file.upsert_view_field(view, 9999, &ViewFieldPatch::default()), Err(TableFileError::NotFound)));
}

#[test]
fn dashboards_round_trip_through_the_relational_api() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name")], ..Default::default() }));

    assert_eq!(ok(file.list_dashboards()), Vec::new());

    let widgets = values(json!({ "w1": { "kind": "chart", "title": "Sales" } }));
    let created = ok(file.upsert_dashboard(None, "Overview", json!({ "sourceTable": table.id, "layout": [] }), &widgets));
    assert_eq!(created.name, "Overview");
    assert_eq!(created.config["sourceTable"], json!(table.id));
    assert!(created.config["sourceTable"].is_i64(), "the relational form holds the table's number, not its object id");
    assert_eq!(created.widgets, widgets);

    let listed = ok(file.list_dashboards());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, created.id);

    let renamed = ok(file.upsert_dashboard(Some(&created.id), "Overview 2", json!({ "sourceTable": table.id }), &Map::new()));
    assert_eq!(renamed.id, created.id);
    assert_eq!(renamed.name, "Overview 2");
    assert_eq!(renamed.widgets, Map::new(), "an empty widgets map clears it");

    ok(file.delete_dashboard(&created.id));
    assert_eq!(ok(file.list_dashboards()), Vec::new());
    assert!(matches!(file.delete_dashboard(&created.id), Err(TableFileError::NotFound)));
}

/// An AI action's instruction is its `prompt`: a `customPrompt` member is not taken as the
/// instruction, and stays in the options as a member the kit does not read.
#[test]
fn a_custom_prompt_member_is_no_instruction() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name")], ..Default::default() }));
    let options = json!({ "aiConfig": { "kind": "customize", "customPrompt": "Write a tagline" } });
    let created = ok(file.create_field(table.id, &FieldSpec { options, ..field("tagline", "ai") }));
    assert_eq!(created.ai_prompt, "");
    assert_eq!(created.options["aiConfig"]["customPrompt"], json!("Write a tagline"));
}

/// An AI field's instruction (`aiPrompt`) is the instruction of its action (`options.aiConfig.kind`):
/// a field given one without an action is refused when it is written, by a create and by an
/// update, not stored to be refused when it runs.
#[test]
fn an_ai_prompt_without_an_action_is_refused_when_written() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec { fields: vec![primary("name")], ..Default::default() }));
    let refused = file.create_field(table.id, &FieldSpec { ai_prompt: "Summarize notes".into(), ..field("summary", "ai") });
    assert!(matches!(refused, Err(TableFileError::Invalid(_))), "{refused:?}");
    let options = json!({ "aiConfig": { "enabled": true } });
    let refused = file.create_field(table.id, &FieldSpec { options, ai_prompt: "Summarize notes".into(), ..field("summary", "ai") });
    assert!(matches!(refused, Err(TableFileError::Invalid(_))), "{refused:?}");
    assert!(ok(file.get_table(table.id)).fields.iter().all(|field| field.name != "summary"), "nothing was stored");
    // With its action, the same instruction is stored and read back under the action's key.
    let options = json!({ "aiConfig": { "kind": "customize" } });
    let created = ok(file.create_field(table.id, &FieldSpec { options, ai_prompt: "Summarize notes".into(), ..field("summary", "ai") }));
    assert_eq!(created.ai_prompt, "Summarize notes");
    assert_eq!(created.options["aiConfig"]["prompt"], json!("Summarize notes"));
    // An AI field without an action yet takes no instruction either.
    let bare = ok(file.create_field(table.id, &field("draft", "ai")));
    let refused = file.update_field(table.id, bare.id, &FieldPatch { ai_prompt: Some("Summarize notes".into()), ..FieldPatch::default() });
    assert!(matches!(refused, Err(TableFileError::Invalid(_))), "{refused:?}");
    assert_eq!(
        ok(file.get_table(table.id)).fields.iter().find(|field| field.id == bare.id).map(|field| field.ai_prompt.clone()),
        Some(String::new())
    );
    let options = json!({ "aiConfig": { "kind": "customize" } });
    let updated = ok(file.update_field(
        table.id,
        bare.id,
        &FieldPatch { options: Some(options), ai_prompt: Some("Summarize notes".into()), ..FieldPatch::default() },
    ));
    assert_eq!(updated.ai_prompt, "Summarize notes");
}

/// No compatibility (D13): a file Kition wrote (`kition-kitable`) and any other SQLite database
/// are refused, and left exactly as they were.
#[test]
fn files_of_another_format_are_refused_untouched() {
    let dir = temp();
    let kition = dir.path().join("old.ktable");
    std::fs::write(
        &kition,
        sqlite_database(
            "CREATE TABLE kition_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO kition_meta VALUES ('format','kition-kitable'),('format_version','1'),('schema_version','4');",
        ),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let other = dir.path().join("other.ktable");
    std::fs::write(&other, sqlite_database("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);")).unwrap_or_else(|err| panic!("{err}"));
    for path in [&kition, &other] {
        let before = std::fs::read(path).unwrap_or_else(|err| panic!("{err}"));
        assert!(TableFile::open_bytes(&before).is_err(), "the bytes of {} are refused", path.display());
        refused_with(&before, "not-a-table");
        assert_eq!(std::fs::read(path).unwrap_or_else(|err| panic!("{err}")), before, "{} is left as it was", path.display());
    }
}
