//! The reads a `TableFile` answers from its index (plan 2026-12-06-table-no-sqlite, stages 7 and
//! 8) against a reference that answers each one the way the relational queries answered it
//! before stage 7 (filters, `ORDER BY position, id`, keyset pages, JSON paths, link order by link
//! id, history newest first), written here over the index's rows (`Index::tables`, `fields`,
//! `views`, `records`, `links`, the id maps, `index::dump` for view configurations and column
//! layouts) and the session's history, on the edges: a cell that holds `null` and one that holds
//! nothing, a name holding `"`, row keys given twice or naming deleted records and other tables'
//! records, pages that start in a gap of positions, column layouts of deleted fields, deleted
//! records and fields by their local ids, links and link candidates, and the record history.

use std::collections::BTreeMap;

use kition_kdm::{ObjectId, Origin};
use kition_table_file::index::{self, Index};
use kition_table_file::{
    CreateOptions, Field, FieldSpec, HistoryEntry, LinkRef, ObjectKind, Record, Table, TableFile, TableFileError, TableSpec, View, ViewField,
    ViewFieldPatch, ViewSpec,
};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn nth<T: Clone>(items: &[T], index: usize) -> T {
    items.get(index).cloned().unwrap_or_else(|| panic!("no item {index}"))
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

fn json_object(text: &str) -> Map<String, Value> {
    serde_json::from_str(text).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The reference: each read as the relational queries answered it before stage 7, over the
// index's rows.

/// The lines of the index's dump that start with `prefix`, without it.
fn dump_lines(index: &Index, prefix: &str) -> Vec<String> {
    index::dump(index).lines().filter_map(|line| line.strip_prefix(prefix).map(str::to_owned)).collect()
}

/// A view's configuration as the dump holds it.
fn view_config(index: &Index, view: i64) -> Map<String, Value> {
    dump_lines(index, &format!("view {view} config=")).first().map(|text| json_object(text)).unwrap_or_default()
}

fn sql_fields(file: &TableFile, table_id: i64) -> Vec<Field> {
    let index = file.index();
    let mut fields: Vec<Field> =
        index.fields(table_id).map(|row| Field { document_id: index.document_id().to_owned(), ..row.field.clone() }).collect();
    fields.sort_by_key(|field| (field.order, field.id));
    fields
}

fn sql_views(file: &TableFile, table_id: i64) -> Vec<View> {
    let index = file.index();
    let mut views: Vec<View> = index
        .views(table_id)
        .map(|row| View {
            id: row.id,
            document_id: index.document_id().to_owned(),
            table_id: row.table,
            title: row.title.clone(),
            view_type: row.view_type.clone(),
            order: row.position,
            locked: row.locked,
            config: view_config(index, row.id),
            created_at: row.times.created_at,
            updated_at: row.times.updated_at,
        })
        .collect();
    views.sort_by_key(|view| (view.order, view.id));
    views
}

fn sql_tables(file: &TableFile) -> Vec<Table> {
    let index = file.index();
    let mut tables: Vec<Table> = index
        .tables()
        .map(|row| Table {
            id: row.id,
            document_id: index.document_id().to_owned(),
            name: row.name.clone(),
            title: row.title.clone(),
            description: row.description.clone(),
            order: row.position,
            primary_field_id: row.primary_field,
            meta: json_object(&row.meta_json),
            fields: sql_fields(file, row.id),
            views: sql_views(file, row.id),
            created_at: row.times.created_at,
            updated_at: row.times.updated_at,
        })
        .collect();
    tables.sort_by_key(|table| (table.order, table.id));
    tables
}

/// Every live record of a table, by `(position, id)`.
fn sql_all(file: &TableFile, table_id: i64) -> Vec<Record> {
    let index = file.index();
    let mut records: Vec<Record> = index
        .live_records()
        .filter(|row| row.table == table_id)
        .map(|row| Record {
            id: row.id,
            document_id: index.document_id().to_owned(),
            table_id: row.table,
            row_key: row.key.to_string(),
            order: row.position,
            values: json_object(&row.values),
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect();
    records.sort_by_key(|record| (record.order, record.id));
    records
}

fn sql_record(file: &TableFile, table_id: i64, record_id: i64) -> Option<Record> {
    sql_all(file, table_id).into_iter().find(|record| record.id == record_id)
}

fn sql_page(file: &TableFile, table_id: i64, limit: i64, offset: i64) -> Vec<Record> {
    let all = sql_all(file, table_id);
    if limit > 0 {
        all.into_iter().filter(|record| record.order > offset.max(0)).take(usize::try_from(limit).unwrap_or(usize::MAX)).collect()
    } else {
        all
    }
}

fn sql_by_row_keys(file: &TableFile, table_id: i64, row_keys: &[String]) -> Vec<Record> {
    let all = sql_all(file, table_id);
    let mut records: Vec<Record> = row_keys.iter().filter_map(|key| all.iter().find(|record| &record.row_key == key).cloned()).collect();
    records.sort_by_key(|record| (record.order, record.id));
    records
}

/// The cells of `names` of each live record of a table, as JSON paths read them: a name whose
/// record holds `null` answers `null`, one it holds nothing of is left out.
fn sql_record_values(file: &TableFile, table_id: i64, names: &[String]) -> Vec<Record> {
    let mut records = sql_all(file, table_id);
    for record in &mut records {
        record.values.retain(|name, _| names.contains(name));
    }
    records
}

fn sql_view_fields(file: &TableFile, view_id: i64) -> Vec<ViewField> {
    let mut layouts: Vec<ViewField> = dump_lines(file.index(), &format!("view {view_id} column "))
        .iter()
        .map(|line| {
            let mut words = line.split(' ');
            let field_id = words.next().and_then(|id| id.parse().ok()).unwrap_or_default();
            let member = |name: &str| line.split(' ').find_map(|word| word.strip_prefix(name)).unwrap_or_default().to_owned();
            ViewField {
                view_id,
                field_id,
                visible: member("visible=") == "true",
                width: member("width=").parse().unwrap_or_default(),
                position: member("position=").parse().unwrap_or_default(),
                frozen: member("frozen=") == "true",
            }
        })
        .collect();
    layouts.sort_by_key(|layout| (layout.position, layout.field_id));
    layouts
}

fn sql_links(file: &TableFile, from_table: i64, from_record: i64, field_id: i64, target: i64, primary: Option<&str>) -> Vec<LinkRef> {
    let index = file.index();
    let mut links: Vec<_> = index
        .links()
        .filter(|link| link.from_table == from_table && link.from == from_record && link.field == field_id && link.to_table == target)
        .filter_map(|link| index.record(link.to).map(|row| (link.id, row.key.to_string(), row.values.clone())))
        .collect();
    links.sort_by_key(|(id, _, _)| *id);
    links.into_iter().map(|(_, row_key, values)| LinkRef { display: display(&values, primary), row_key }).collect()
}

fn sql_candidates(file: &TableFile, target: i64, primary: Option<&str>, query: &str, limit: usize) -> Vec<LinkRef> {
    let needle = query.trim().to_lowercase();
    let mut out = Vec::new();
    for record in sql_all(file, target) {
        if out.len() >= limit {
            break;
        }
        let text = display(&Value::Object(record.values).to_string(), primary);
        if !needle.is_empty() && !text.to_lowercase().contains(&needle) {
            continue;
        }
        out.push(LinkRef { row_key: record.row_key, display: text });
    }
    out
}

/// A record's display text: its value of the primary field, as text.
fn display(values: &str, primary: Option<&str>) -> String {
    let Some(primary) = primary else {
        return String::new();
    };
    match json_object(values).get(primary) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn sql_history(file: &TableFile, table_id: i64, record_id: i64, limit: i64, offset: i64) -> (Vec<HistoryEntry>, i64) {
    let mut entries: Vec<HistoryEntry> =
        file.session().history().into_iter().filter(|entry| entry.table_id == table_id && entry.record_id == record_id).collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let total = i64::try_from(entries.len()).unwrap_or_default();
    let entries = if limit > 0 {
        entries.into_iter().skip(usize::try_from(offset.max(0)).unwrap_or(0)).take(usize::try_from(limit).unwrap_or(usize::MAX)).collect()
    } else {
        entries
    };
    (entries, total)
}

/// The id of each kind of object.
fn ids(index: &Index, kind: ObjectKind) -> &kition_table_file::index::IdMap {
    match kind {
        ObjectKind::Table => index.table_ids(),
        ObjectKind::Field => index.field_ids(),
        ObjectKind::View => index.view_ids(),
        ObjectKind::Record => index.record_ids(),
    }
}

/// Whether the object at local id `id` is live.
fn is_live(index: &Index, kind: ObjectKind, id: i64) -> bool {
    match kind {
        ObjectKind::Table => index.table(id).is_some(),
        ObjectKind::Field => index.field(id).is_some(),
        ObjectKind::View => index.view(id).is_some(),
        ObjectKind::Record => index.record(id).is_some(),
    }
}

/// `local_id` (live or deleted) and `live_local_id` of the index's id maps.
fn sql_local(file: &TableFile, kind: ObjectKind, tool_id: &str) -> (Option<i64>, Option<i64>) {
    let any = ids(file.index(), kind).id(&ObjectId::from_string(tool_id.to_owned()));
    (any, any.filter(|id| is_live(file.index(), kind, *id)))
}

fn sql_tool_id(file: &TableFile, kind: ObjectKind, id: i64) -> Option<String> {
    ids(file.index(), kind).object(id).map(ToString::to_string)
}

fn sql_owner(file: &TableFile, kind: ObjectKind, id: i64) -> Option<i64> {
    let index = file.index();
    match kind {
        ObjectKind::Table => None,
        ObjectKind::Field => index.field(id).map(|row| row.field.table_id),
        ObjectKind::View => index.view(id).map(|row| row.table),
        ObjectKind::Record => index.record(id).map(|row| row.table),
    }
}

// ---------------------------------------------------------------------------
// The document.

/// People (name), Tasks (title, notes, points, a formula of points, a link to People with a
/// lookup of the name, and a field named with a `"`), records with cells set, cleared and never
/// set, a deleted record of each table, a deleted field with a column width, and links.
struct Doc {
    file: TableFile,
    people: Table,
    tasks: Table,
    owner: Field,
    deleted_field: Field,
    /// Tasks' records by title, live ones.
    tasks_by_title: BTreeMap<String, Record>,
    deleted_task: Record,
    deleted_person: Record,
}

fn doc() -> Doc {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "Reads".into(), ..CreateOptions::default() }));
    file.set_origin(Origin::person("user:test"));
    let people = ok(file.create_table(&TableSpec {
        name: "people".into(),
        title: "People".into(),
        fields: vec![FieldSpec { primary: true, ..field("Name", "text") }],
        ..TableSpec::default()
    }));
    let tasks = ok(file.create_table(&TableSpec {
        name: "tasks".into(),
        title: "Tasks".into(),
        fields: vec![FieldSpec { primary: true, ..field("Title", "text") }, field("Notes", "text"), field("Points", "number")],
        ..TableSpec::default()
    }));
    ok(file.create_field(tasks.id, &FieldSpec { formula: "{points} * 2".into(), ..field("Double", "formula") }));
    let owner = ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "target_table_id": people.id }), ..field("Owner", "link_to_record") }));
    let name = nth(&ok(file.list_fields(people.id)), 0);
    ok(file
        .create_field(tasks.id, &FieldSpec { options: json!({ "link_field_id": owner.id, "target_field_id": name.id }), ..field("Who", "lookup") }));
    ok(file.create_field(tasks.id, &FieldSpec { name: "say \"hi\"".into(), ..field("Quoted", "text") }));
    let deleted_field = ok(file.create_field(tasks.id, &field("Scratch", "text")));

    let folks =
        ok(file.create_records(people.id, &[object(json!({ "name": "Alice" })), object(json!({ "name": "Bob" })), object(json!({ "name": "Cy" }))]));
    let rows: Vec<Map<String, Value>> = (0..12)
        .map(|index| {
            let mut row = object(json!({ "title": format!("t{index}") }));
            if index % 3 == 0 {
                row.insert("notes".into(), json!(format!("n{index}")));
            }
            if index % 4 == 0 {
                row.insert("points".into(), json!(index));
            }
            if index % 5 == 0 {
                row.insert("say \"hi\"".into(), json!("q"));
            }
            row.insert("scratch".into(), json!("s"));
            row
        })
        .collect();
    let created = ok(file.create_records(tasks.id, &rows));
    // A cell cleared after it was set.
    ok(file.update_record(tasks.id, nth(&created, 0).id, &object(json!({ "notes": null })), None));
    // Links: one task to two people, one to one, one to a person deleted later.
    ok(file.replace_record_links(tasks.id, nth(&created, 1).id, owner.id, &[nth(&folks, 1).row_key, nth(&folks, 0).row_key]));
    ok(file.replace_record_links(tasks.id, nth(&created, 2).id, owner.id, &[nth(&folks, 2).row_key]));
    ok(file.replace_record_links(tasks.id, nth(&created, 3).id, owner.id, &[nth(&folks, 2).row_key, nth(&folks, 0).row_key]));
    // A column width on the field deleted next, and on a live one.
    let view = nth(&ok(file.get_table(tasks.id)).views, 0);
    ok(file.upsert_view_field(view.id, deleted_field.id, &ViewFieldPatch { width: Some(240), ..ViewFieldPatch::default() }));
    ok(file.upsert_view_field(view.id, owner.id, &ViewFieldPatch { width: Some(300), visible: Some(false), ..ViewFieldPatch::default() }));
    ok(file.delete_field(tasks.id, deleted_field.id));
    // Gaps in the positions: deleted records, one of them linked to.
    let deleted_task = nth(&created, 5);
    ok(file.delete_record(tasks.id, deleted_task.id));
    ok(file.delete_record(tasks.id, nth(&created, 6).id));
    let deleted_person = nth(&folks, 2);
    ok(file.delete_record(people.id, deleted_person.id));
    // A second view.
    ok(file.create_view(tasks.id, &ViewSpec { title: "Board".into(), view_type: "kanban".into(), ..ViewSpec::default() }));
    let tasks_by_title = ok(file.list_records(tasks.id))
        .into_iter()
        .map(|record| (record.values.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(), record))
        .collect();
    Doc {
        people: ok(file.get_table(people.id)),
        tasks: ok(file.get_table(tasks.id)),
        owner,
        deleted_field,
        tasks_by_title,
        deleted_task,
        deleted_person,
        file,
    }
}

fn task(doc: &Doc, title: &str) -> Record {
    doc.tasks_by_title.get(title).cloned().unwrap_or_else(|| panic!("no task {title}"))
}

// ---------------------------------------------------------------------------
// The reads.

#[test]
fn tables_fields_and_views_read_as_the_index_rows_hold_them() {
    let d = doc();
    assert_eq!(ok(d.file.list_tables()), sql_tables(&d.file));
    for table in sql_tables(&d.file) {
        assert_eq!(ok(d.file.get_table(table.id)), table);
        assert_eq!(ok(d.file.list_fields(table.id)), sql_fields(&d.file, table.id));
        for field in &table.fields {
            assert_eq!(&ok(d.file.get_field(table.id, field.id)), field);
        }
        for view in &table.views {
            assert_eq!(&ok(d.file.get_view(table.id, view.id)), view);
        }
    }
    // A deleted field, a field of another table, a table that is not there.
    assert!(matches!(d.file.get_field(d.tasks.id, d.deleted_field.id), Err(TableFileError::NotFound)));
    assert!(matches!(d.file.get_field(d.people.id, d.owner.id), Err(TableFileError::NotFound)));
    assert!(matches!(d.file.get_table(999), Err(TableFileError::NotFound)));
    assert_eq!(ok(d.file.list_fields(999)), sql_fields(&d.file, 999));
    assert_eq!(ok(d.file.info()).title, "Reads");
}

#[test]
fn cells_that_hold_null_and_cells_that_hold_nothing_read_apart() {
    let d = doc();
    let names: Vec<String> =
        ["title", "notes", "points", "double", "who", "owner", "scratch", "nothing"].iter().map(|name| (*name).to_owned()).collect();
    let read = ok(d.file.list_record_values(d.tasks.id, &names));
    assert_eq!(read, sql_record_values(&d.file, d.tasks.id, &names));
    // The cleared cell and a never-set one are told apart.
    let cleared = read.iter().find(|record| record.row_key == task(&d, "t0").row_key).map(|record| record.values.contains_key("notes"));
    let never = read.iter().find(|record| record.row_key == task(&d, "t1").row_key).map(|record| record.values.contains_key("notes"));
    let sql = sql_record_values(&d.file, d.tasks.id, &names);
    assert_eq!(cleared, sql.iter().find(|record| record.row_key == task(&d, "t0").row_key).map(|record| record.values.contains_key("notes")));
    assert_eq!(never, sql.iter().find(|record| record.row_key == task(&d, "t1").row_key).map(|record| record.values.contains_key("notes")));
    // A name holding `"`.
    let quoted = vec!["say \"hi\"".to_owned(), "title".to_owned()];
    assert_eq!(ok(d.file.list_record_values(d.tasks.id, &quoted)), sql_record_values(&d.file, d.tasks.id, &quoted));
    // With a filter on the records' JSON text: the same records, and only they.
    let mut keep = |json: &str| json.contains("\"n");
    let kept = ok(d.file.list_record_values_where(d.tasks.id, &names, &mut keep));
    let expected: Vec<Record> = sql_record_values(&d.file, d.tasks.id, &names)
        .into_iter()
        .filter(|record| {
            sql_page(&d.file, d.tasks.id, 0, 0)
                .iter()
                .any(|whole| whole.id == record.id && Value::Object(whole.values.clone()).to_string().contains("\"n"))
        })
        .collect();
    assert_eq!(kept, expected);
    // The cells come with their values as the read answers them, read again unchanged.
    let cells = ok(d.file.list_record_cells(d.tasks.id, &names, None));
    let again = ok(d.file.list_record_cells(d.tasks.id, &names, None));
    assert_eq!(cells, again);
    for (record, cells) in &cells {
        for (name, cell) in names.iter().zip(cells) {
            assert_eq!(cell.value.as_ref(), record.values.get(name), "{name} of {}", record.row_key);
        }
    }
}

#[test]
fn row_keys_given_twice_deleted_or_of_another_table_read_as_the_index_rows_give_them() {
    let d = doc();
    let t3 = task(&d, "t3").row_key;
    let t1 = task(&d, "t1").row_key;
    let keys = vec![
        t3.clone(),
        t1.clone(),
        t3.clone(),
        d.deleted_task.row_key.clone(),
        nth(&ok(d.file.list_records(d.people.id)), 0).row_key,
        "no-such-record".to_owned(),
        t1,
    ];
    let read = ok(d.file.records_by_row_keys(d.tasks.id, &keys));
    assert_eq!(read, sql_by_row_keys(&d.file, d.tasks.id, &keys));
    assert_eq!(read.iter().filter(|record| record.row_key == t3).count(), 2, "a key given twice answers twice");
    assert_eq!(ok(d.file.records_by_row_keys(d.tasks.id, &[])), sql_by_row_keys(&d.file, d.tasks.id, &[]));
}

#[test]
fn pages_read_across_the_gaps_deleted_records_leave() {
    let d = doc();
    let positions: Vec<i64> = sql_page(&d.file, d.tasks.id, 0, 0).iter().map(|record| record.order).collect();
    let last = positions.last().copied().unwrap_or_default();
    for limit in [0, 1, 3, 100] {
        for offset in -1..=last + 1 {
            assert_eq!(
                ok(d.file.list_records_page(d.tasks.id, limit, offset)),
                sql_page(&d.file, d.tasks.id, limit, offset),
                "limit {limit}, offset {offset}"
            );
        }
    }
    assert_eq!(ok(d.file.list_records(d.tasks.id)), sql_page(&d.file, d.tasks.id, 0, 0));
    assert_eq!(ok(d.file.count_records(d.tasks.id)), i64::try_from(positions.len()).unwrap_or_default());
    assert_eq!(ok(d.file.list_records_page(999, 0, 0)), sql_page(&d.file, 999, 0, 0));
}

#[test]
fn column_layouts_of_deleted_fields_read_as_the_index_rows_hold_them() {
    let mut d = doc();
    for table in [&d.tasks, &d.people] {
        for view in &table.views {
            assert_eq!(ok(d.file.list_view_fields(view.id)), sql_view_fields(&d.file, view.id), "view {}", view.title);
        }
    }
    // Patching a live column answers its row; one the view holds nothing for, the defaults.
    let view = nth(&d.tasks.views, 1);
    let title = nth(&d.tasks.fields, 0);
    let answered = ok(d.file.upsert_view_field(view.id, title.id, &ViewFieldPatch { frozen: Some(true), ..ViewFieldPatch::default() }));
    let row = sql_view_fields(&d.file, view.id).into_iter().find(|layout| layout.field_id == title.id);
    assert_eq!(
        Some(answered),
        row.or(Some(ViewField { view_id: view.id, field_id: title.id, visible: true, width: 180, position: 0, frozen: false }))
    );
    assert_eq!(ok(d.file.list_view_fields(view.id)), sql_view_fields(&d.file, view.id));
    // A deleted field's column cannot be patched; a deleted view has no layouts.
    assert!(matches!(
        d.file.upsert_view_field(nth(&d.tasks.views, 0).id, d.deleted_field.id, &ViewFieldPatch { width: Some(90), ..ViewFieldPatch::default() }),
        Err(TableFileError::NotFound)
    ));
    ok(d.file.delete_view(d.tasks.id, view.id));
    assert!(matches!(d.file.list_view_fields(view.id), Err(TableFileError::NotFound)));
}

#[test]
fn deleted_records_and_fields_read_as_the_index_rows_hold_them() {
    let d = doc();
    assert_eq!(sql_record(&d.file, d.tasks.id, d.deleted_task.id), None);
    assert!(matches!(d.file.get_record(d.tasks.id, d.deleted_task.id), Err(TableFileError::NotFound)));
    for record in sql_page(&d.file, d.tasks.id, 0, 0) {
        assert_eq!(Some(ok(d.file.get_record(d.tasks.id, record.id))), sql_record(&d.file, d.tasks.id, record.id));
        assert!(matches!(d.file.get_record(d.people.id, record.id), Err(TableFileError::NotFound)), "a record of another table");
    }
    for (kind, tool_id, id) in [
        (ObjectKind::Record, d.deleted_task.row_key.clone(), d.deleted_task.id),
        (ObjectKind::Record, d.deleted_person.row_key.clone(), d.deleted_person.id),
        (ObjectKind::Record, task(&d, "t4").row_key, task(&d, "t4").id),
        (ObjectKind::Field, ok(d.file.tool_id(ObjectKind::Field, d.deleted_field.id).ok_or("no tool id")), d.deleted_field.id),
        (ObjectKind::Field, ok(d.file.tool_id(ObjectKind::Field, d.owner.id).ok_or("no tool id")), d.owner.id),
        (ObjectKind::Table, ok(d.file.tool_id(ObjectKind::Table, d.tasks.id).ok_or("no tool id")), d.tasks.id),
        (ObjectKind::View, ok(d.file.tool_id(ObjectKind::View, nth(&d.tasks.views, 0).id).ok_or("no tool id")), nth(&d.tasks.views, 0).id),
    ] {
        let (any, live) = sql_local(&d.file, kind, &tool_id);
        assert_eq!(d.file.local_id(kind, &tool_id), any, "{kind:?} {tool_id}");
        assert_eq!(d.file.live_local_id(kind, &tool_id), live, "{kind:?} {tool_id}");
        assert_eq!(d.file.tool_id(kind, id), sql_tool_id(&d.file, kind, id), "{kind:?} {id}");
        if kind != ObjectKind::Table {
            assert_eq!(d.file.owner_table(kind, id), sql_owner(&d.file, kind, id), "{kind:?} {id}");
        }
    }
    assert_eq!(d.file.local_id(ObjectKind::Record, "no-such-record"), None);
    assert_eq!(d.file.tool_id(ObjectKind::Record, 999), None);
}

#[test]
fn links_and_link_candidates_read_as_the_index_rows_give_them() {
    let d = doc();
    let name = nth(&d.people.fields, 0).name;
    for record in sql_page(&d.file, d.tasks.id, 0, 0) {
        assert_eq!(
            ok(d.file.list_record_links(d.tasks.id, record.id, d.owner.id)),
            sql_links(&d.file, d.tasks.id, record.id, d.owner.id, d.people.id, Some(&name)),
            "{}",
            record.row_key
        );
    }
    for (query, limit) in [("", 0), ("", 1), ("a", 25), ("B", 25), ("zz", 25), ("", 101)] {
        let limit_used = if limit <= 0 || limit > 100 { 25 } else { limit };
        assert_eq!(
            ok(d.file.list_link_candidates(d.owner.id, query, limit)),
            sql_candidates(&d.file, d.people.id, Some(&name), query, usize::try_from(limit_used).unwrap_or(25)),
            "{query:?} {limit}"
        );
    }
    // Not a link field, a deleted field.
    assert!(
        matches!(d.file.list_link_candidates(d.deleted_field.id, "", 0), Err(TableFileError::Invalid(message)) if message == "link field not found: sql: no rows in result set")
    );
    assert!(
        matches!(d.file.list_link_candidates(nth(&d.tasks.fields, 0).id, "", 0), Err(TableFileError::Invalid(message)) if message == "link field is missing target_table_id")
    );
}

#[test]
fn record_history_reads_as_the_session_holds_it() {
    let d = doc();
    let mut records: Vec<(i64, i64)> = sql_page(&d.file, d.tasks.id, 0, 0).iter().map(|record| (d.tasks.id, record.id)).collect();
    records.push((d.tasks.id, d.deleted_task.id));
    records.push((d.people.id, d.deleted_person.id));
    records.push((d.people.id, d.deleted_task.id));
    for (table, record) in records {
        for (limit, offset) in [(0, 0), (1, 0), (2, 1), (5, -3), (3, 100)] {
            assert_eq!(
                ok(d.file.list_record_history(table, record, limit, offset)),
                sql_history(&d.file, table, record, limit, offset),
                "{table}/{record} {limit} {offset}"
            );
        }
    }
}
