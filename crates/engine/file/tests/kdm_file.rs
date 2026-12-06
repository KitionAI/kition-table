//! `TableFile` on the KDM: every mutation is one stored change and one undo step, a copy's
//! changes taken in are repaired by later undos, and failures leave the session's store and
//! memory consistent.

#![allow(clippy::disallowed_methods, reason = "native timing tests read the clock")]

use std::time::Instant;

use kition_kdm::Origin;
use kition_table_file::kdm::store;
use kition_table_file::{
    CellEdit, CreateOptions, FieldPatch, FieldSpec, FilterRule, FilterTree, FilterTreeChild, TableFile, TableOp, TablePatch, TableSpec,
    ViewFieldPatch, ViewPatch, ViewSort, ViewSpec,
};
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

fn create() -> TableFile {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "Doc".into(), ..CreateOptions::default() }));
    file.set_origin(Origin::person("user:test"));
    file
}

/// The document saved, and its file opened again.
fn reopen(file: &TableFile) -> TableFile {
    let mut file = ok(TableFile::open_bytes(&ok(file.content_bytes())));
    file.set_origin(Origin::person("user:test"));
    file
}

fn change_rows(file: &TableFile) -> i64 {
    ok(file.conn().query_row("SELECT COUNT(*) FROM kition_kdm_changes", [], |row| row.get(0)))
}

/// A table "Tasks" (title, status, done) with one record.
fn tasks(file: &mut TableFile) -> (i64, i64) {
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![FieldSpec { primary: true, ..field("Title", "text") }, field("Status", "text"), field("Done", "checkbox")],
        ..TableSpec::default()
    }));
    let record = ok(file.create_record(table.id, &values(json!({ "title": "Write" }))));
    (table.id, record.id)
}

/// Everything the relational API reads, by integer id.
fn picture(file: &TableFile) -> Value {
    let mut tables = Vec::new();
    for table in ok(file.list_tables()) {
        let records: Vec<Value> =
            ok(file.list_records(table.id)).into_iter().map(|record| json!([record.id, record.row_key, record.order, record.values])).collect();
        let fields: Vec<Value> = table
            .fields
            .iter()
            .map(|field| json!([field.id, field.name, field.title, field.field_type, field.order, field.options, field.is_primary]))
            .collect();
        let views: Vec<Value> = table.views.iter().map(|view| json!([view.id, view.title, view.view_type, view.order, view.config])).collect();
        tables.push(json!({
            "id": table.id,
            "name": table.name,
            "title": table.title,
            "order": table.order,
            "primary": table.primary_field_id,
            "fields": fields,
            "views": views,
            "records": records,
        }));
    }
    Value::Array(tables)
}

#[test]
fn every_mutation_is_one_change_row_and_one_undo_step() {
    let mut file = create();
    let mut rows = change_rows(&file);
    let mut undo_steps = 0;
    let mut step = |file: &TableFile, undoable: bool, what: &str| {
        let now = change_rows(file);
        assert_eq!(now, rows + 1, "{what} wrote one change row");
        rows = now;
        if undoable {
            undo_steps += 1;
        }
    };

    let table = ok(file.create_table(&TableSpec { title: "Tasks".into(), ..TableSpec::default() }));
    step(&file, true, "create_table");
    let people = ok(file.create_table(&TableSpec { title: "People".into(), ..TableSpec::default() }));
    step(&file, true, "create_table");
    ok(file.update_table(table.id, &TablePatch { title: Some("Work".into()), ..TablePatch::default() }));
    step(&file, true, "update_table");
    let status = ok(file.create_field(table.id, &field("Status", "text")));
    step(&file, true, "create_field");
    let copy = ok(file.duplicate_field(table.id, status.id));
    step(&file, true, "duplicate_field");
    ok(file.update_field(table.id, status.id, &FieldPatch { title: Some("State".into()), ..FieldPatch::default() }));
    step(&file, true, "update_field");
    let link = ok(file.create_field(table.id, &FieldSpec { options: json!({ "target_table_id": people.id }), ..field("Owner", "link_to_record") }));
    step(&file, true, "create_field (link)");
    assert_eq!(link.options.get("target_table_id"), Some(&json!(people.id)));
    let view = ok(file.create_view(table.id, &ViewSpec { title: "Board".into(), view_type: "kanban".into(), config: Value::Null }));
    step(&file, true, "create_view");
    ok(file.update_view(table.id, view.id, &ViewPatch { config: Some(json!({ "row_height": "tall" })), ..ViewPatch::default() }));
    step(&file, true, "update_view");
    let record = ok(file.create_record(table.id, &values(json!({ "title": "A" }))));
    step(&file, true, "create_record");
    let person = ok(file.create_record(people.id, &values(json!({ "title": "Ann" }))));
    step(&file, true, "create_record");
    ok(file.update_record(table.id, record.id, &values(json!({ status.name.clone(): "todo" })), None));
    step(&file, true, "update_record");
    let refs = ok(file.replace_record_links(table.id, record.id, link.id, std::slice::from_ref(&person.row_key)));
    assert_eq!(refs.len(), 1);
    step(&file, true, "replace_record_links");
    ok(file.delete_record_links(table.id, record.id, link.id, std::slice::from_ref(&person.row_key)));
    step(&file, true, "delete_record_links");
    let tree = FilterTree {
        conjunction: "and".into(),
        children: vec![FilterTreeChild {
            group: None,
            condition: Some(FilterRule { field_id: status.id, operator: "is".into(), value: json!("todo") }),
        }],
    };
    ok(file.save_filter_tree(view.id, Some(&tree)));
    step(&file, true, "save_filter_tree");
    assert_eq!(ok(file.load_filter_tree(view.id)), Some(tree));
    let sorts = vec![ViewSort { field_id: status.id, direction: "desc".into() }];
    ok(file.replace_view_sorts(view.id, &sorts));
    step(&file, true, "replace_view_sorts");
    assert_eq!(ok(file.list_view_sorts(view.id)), sorts);
    ok(file.replace_view_groups(view.id, &sorts));
    step(&file, true, "replace_view_groups");
    assert_eq!(ok(file.list_view_groups(view.id)), sorts);
    // The table editor writes whole configs without sorts or groups; they are kept.
    ok(file.update_view(table.id, view.id, &ViewPatch { config: Some(json!({ "row_height": "short" })), ..ViewPatch::default() }));
    step(&file, true, "update_view");
    assert_eq!(ok(file.list_view_sorts(view.id)), sorts);
    let layout = ok(file.upsert_view_field(view.id, status.id, &ViewFieldPatch { width: Some(300), ..ViewFieldPatch::default() }));
    assert_eq!(layout.width, 300);
    step(&file, false, "upsert_view_field (width)");
    let layout = ok(file.upsert_view_field(view.id, status.id, &ViewFieldPatch { visible: Some(false), ..ViewFieldPatch::default() }));
    assert!(!layout.visible);
    step(&file, true, "upsert_view_field (visible)");
    let copied = ok(file.bulk_copy_records(table.id, std::slice::from_ref(&record.row_key), 0));
    assert_eq!(copied.copied_count, 1);
    step(&file, true, "bulk_copy_records");
    let deleted = ok(file.bulk_delete_records(table.id, &copied.new_row_keys));
    assert_eq!(deleted.deleted_count, 1);
    step(&file, true, "bulk_delete_records");
    let (created, _) = ok(file.transact(&[
        TableOp::RecordsCreate { table_id: table.id, at: None, records: vec![values(json!({ "title": "B" })), values(json!({ "title": "C" }))] },
        TableOp::CellsSet {
            table_id: table.id,
            records: vec![CellEdit { row_key: record.row_key.clone(), values: values(json!({ status.name.clone(): "done" })) }],
        },
    ]));
    assert_eq!(created.len(), 2);
    step(&file, true, "transact");
    ok(file.delete_record(table.id, record.id));
    step(&file, true, "delete_record");
    ok(file.delete_view(table.id, view.id));
    step(&file, true, "delete_view");
    ok(file.delete_field(table.id, copy.id));
    step(&file, true, "delete_field");
    ok(file.delete_table(people.id));
    step(&file, true, "delete_table");

    let mut undone = 0;
    while ok(file.undo()).0 {
        undone += 1;
        assert!(undone <= undo_steps, "more undo steps than mutations");
    }
    assert_eq!(undone, undo_steps);
    assert!(ok(file.list_tables()).is_empty(), "everything was undone");
    assert!(!file.can_undo());
    assert!(file.can_redo());
}

#[test]
fn undo_of_create_table_removes_it_and_redo_restores_the_same_ids() {
    let mut file = create();
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![field("Title", "text"), field("Notes", "long_text")],
        ..TableSpec::default()
    }));
    let (done, change) = ok(file.undo());
    assert!(done);
    assert!(change.tables.contains(&table.id));
    assert!(ok(file.list_tables()).is_empty());
    let (done, _) = ok(file.redo());
    assert!(done);
    let restored = ok(file.get_table(table.id));
    assert_eq!(restored.name, table.name);
    let ids = |table: &kition_table_file::Table| {
        (table.fields.iter().map(|f| f.id).collect::<Vec<_>>(), table.views.iter().map(|v| v.id).collect::<Vec<_>>(), table.primary_field_id)
    };
    assert_eq!(ids(&restored), ids(&table));
    let (done, _) = ok(file.redo());
    assert!(!done, "nothing left to redo");
}

#[test]
fn a_failed_append_leaves_file_and_replica_consistent() {
    let mut file = create();
    let (table_id, record_id) = tasks(&mut file);
    let state = ok(file.replica().state_hash());
    let rows = change_rows(&file);
    ok(file.conn().execute_batch(
        "CREATE TRIGGER fail_append BEFORE INSERT ON kition_kdm_changes \
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    ));
    let failed = file.update_record(table_id, record_id, &values(json!({ "status": "lost" })), None);
    assert!(failed.is_err());
    assert_eq!(change_rows(&file), rows);
    assert_eq!(ok(file.replica().state_hash()), state, "memory did not run ahead");
    assert_eq!(ok(file.get_record(table_id, record_id)).values.get("status"), None);
    ok(file.conn().execute_batch("DROP TRIGGER fail_append;"));
    ok(file.update_record(table_id, record_id, &values(json!({ "status": "kept" })), None));
    assert_eq!(change_rows(&file), rows + 1);
    let state = ok(file.replica().state_hash());
    let reopened = reopen(&file);
    assert_eq!(ok(reopened.replica().state_hash()), state);
    assert_eq!(ok(reopened.get_record(table_id, record_id)).values.get("status"), Some(&json!("kept")));
}

#[test]
fn a_thousand_cell_edits_are_one_change_row() {
    let mut file = create();
    let (table_id, _) = tasks(&mut file);
    let rows: Vec<Map<String, Value>> = (0..1000).map(|index| values(json!({ "title": format!("Row {index}") }))).collect();
    let start = Instant::now();
    let (created, change) = ok(file.transact(&[TableOp::RecordsCreate { table_id, at: None, records: rows }]));
    let create_time = start.elapsed();
    assert_eq!(created.len(), 1000);
    assert_eq!(change.records_upserted.len(), 1000);
    let before = change_rows(&file);
    let edits: Vec<CellEdit> = created
        .iter()
        .enumerate()
        .map(|(index, key)| CellEdit { row_key: key.clone(), values: values(json!({ "status": format!("s{index}"), "done": index % 2 == 0 })) })
        .collect();
    let start = Instant::now();
    let (_, change) = ok(file.transact(&[TableOp::CellsSet { table_id, records: edits }]));
    let set_time = start.elapsed();
    println!("transact: 1,000 records.create in {create_time:?}, 1,000 cells.set in {set_time:?}");
    assert_eq!(change_rows(&file), before + 1);
    assert_eq!(change.records_upserted.len(), 1000);
    let (done, _) = ok(file.undo());
    assert!(done);
    assert!(ok(file.list_records(table_id)).iter().all(|record| record.values.get("status").is_none()), "one undo step reverts every edit");
    let reopened = reopen(&file);
    assert_eq!(ok(reopened.count_records(table_id)), 1001);
}

#[test]
fn reopening_after_compaction_reads_the_same() {
    let mut file = create();
    let (table_id, record_id) = tasks(&mut file);
    for index in 0..520 {
        ok(file.update_record(table_id, record_id, &values(json!({ "status": format!("v{index}") })), None));
    }
    let (generation, _) = ok(store::stored_position(file.conn()));
    assert!(generation > 1, "the log was compacted");
    assert!(change_rows(&file) < 500);
    let before = picture(&file);
    let state = ok(file.replica().state_hash());
    let mut reopened = reopen(&file);
    assert_eq!(picture(&reopened), before);
    assert_eq!(ok(reopened.replica().state_hash()), state);
    ok(reopened.update_record(table_id, record_id, &values(json!({ "status": "after" })), None));
    let again = reopen(&reopened);
    assert_eq!(ok(again.get_record(table_id, record_id)).values.get("status"), Some(&json!("after")));
}

#[test]
#[ignore]
fn sequential_write_timings() {
    let mut file = create();
    let (table_id, record_id) = tasks(&mut file);
    let start = Instant::now();
    for index in 0..2000 {
        ok(file.create_record(table_id, &values(json!({ "title": format!("Row {index}") }))));
        if (index + 1) % 500 == 0 {
            println!("{} create_record calls: {:?}", index + 1, start.elapsed());
        }
    }
    let start = Instant::now();
    for index in 0..200 {
        ok(file.update_record(table_id, record_id, &values(json!({ "status": format!("v{index}") })), None));
    }
    println!("200 update_record calls at 2,000 records: {:?}", start.elapsed());

    let rows: Vec<Map<String, Value>> = (0..10_000).map(|index| values(json!({ "title": format!("Bulk {index}"), "status": "new" }))).collect();
    let start = Instant::now();
    for chunk in rows.chunks(500) {
        ok(file.create_records(table_id, chunk));
    }
    println!("10,000 rows in batches of 500: {:?}", start.elapsed());
    let bytes = ok(file.content_bytes());
    let start = Instant::now();
    let reopened = ok(TableFile::open_bytes(&bytes));
    println!("open with {} records: {:?}", ok(reopened.count_records(table_id)), start.elapsed());
}

// ---------------------------------------------------------------------------
// Review fixes: repair after undo.

#[test]
fn an_undo_that_revives_a_taken_name_is_repaired() {
    let mut first = create();
    let (table_id, _) = tasks(&mut first);
    let status = ok(first.list_fields(table_id)).into_iter().find(|field| field.name == "status").unwrap_or_else(|| panic!("a status field"));
    ok(first.delete_field(table_id, status.id));
    // Another copy of the document takes the name, and its change reaches this one.
    let mut second = ok(TableFile::create_from_replica_in_memory(&ok(first.export_replica_changes(&kition_kdm::Version::empty()))));
    second.set_origin(Origin::person("user:other"));
    let taken = ok(second.create_field(table_id, &field("Status", "text")));
    assert_eq!(taken.name, "status");
    let since = first.replica_version();
    ok(first.import_replica_changes(&ok(second.export_replica_changes(&since))));
    let (done, _) = ok(first.undo());
    assert!(done);
    let mut names: Vec<String> = ok(first.list_fields(table_id)).into_iter().map(|field| field.name).collect();
    let count = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count, "field names stay unique: {names:?}");
    assert!(names.contains(&"status".to_owned()));
    assert!(names.contains(&"status_2".to_owned()));
}
