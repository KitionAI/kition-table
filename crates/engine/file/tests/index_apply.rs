//! `Index::apply` write by write (plan 2026-12-06-table-no-sqlite, stages 6a, 6b and 8).
//!
//! A `TableFile` applies every write to its index. After each write the index must hold exactly
//! what applying the whole KDM state again to a copy of it gives (`index::dump`, line for line):
//! rows, positions, record values (derived ones included), links and the field dependency graph,
//! with every id kept; every id given out before names the same object (plan D7); the change the
//! write reports names every row that differs before and after it; and the record history it
//! adds is what changed in the records (`tests/common`). A refused write changes nothing.
//! Tables, fields and views are created, renamed, moved and deleted, undone and redone, and taken
//! in from a peer; a deleted object gets its id back when an undo restores it (plan D7). Records
//! and links are edited (cells of every field type derivation reads, multi- and single-target
//! links, a pasted block, records created, moved, copied, deleted and restored, a record others
//! link to deleted and the delete undone), locally and by a peer. After each write
//! `record.history` must also answer for every record what the session's history holds, whole
//! and in pages.

mod common;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use kition_kdm::testing::Rng;
use kition_kdm::{ObjectId, Origin, Version};
use kition_table_file::index::{self, Index};
use kition_table_file::{
    CellEdit, CreateAt, CreateOptions, Field, FieldPatch, FieldSpec, TableFile, TableFileError, TableOp, TablePatch, TableSpec, ViewFieldPatch,
    ViewPatch, ViewSpec,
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

fn primary(title: &str) -> FieldSpec {
    FieldSpec { primary: true, ..field(title, "text") }
}

fn table_spec(title: &str, fields: Vec<FieldSpec>) -> TableSpec {
    TableSpec { name: title.into(), title: title.into(), fields, ..TableSpec::default() }
}

fn person() -> Origin {
    Origin::person("user:test")
}

fn new_file() -> TableFile {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "T".into(), ..CreateOptions::default() }));
    file.set_origin(person());
    agrees(&file, "a new file");
    file
}

thread_local! {
    /// Each file's index and history length at its last check, by its KDM state's actor.
    static CHECKED: RefCell<HashMap<String, (Index, usize)>> = RefCell::new(HashMap::new());
}

fn key(file: &TableFile) -> String {
    format!("{:?}", file.kdm_state().actor())
}

/// The file's index and history length at its last check, if it was checked.
fn last_checked(file: &TableFile) -> Option<(Index, usize)> {
    CHECKED.with(|checked| checked.borrow().get(&key(file)).cloned())
}

/// The index agrees with its KDM state and keeps the ids it gave out (see the module
/// documentation), and `record.history` answers what the session holds; the state is kept for
/// the next check.
fn agrees(file: &TableFile, context: &str) {
    common::agrees_with_kdm_state(file.index(), file.kdm_state(), context);
    if let Some((before, _)) = last_checked(file) {
        common::ids_kept(&before, file.index(), context);
    }
    histories_agree(file, context);
    CHECKED.with(|checked| checked.borrow_mut().insert(key(file), (file.index().clone(), file.session().history().len())));
}

/// `record.history` reads, for each record, what the session's history holds, whole and in
/// pages.
fn histories_agree(file: &TableFile, context: &str) {
    let session = file.session().history();
    let records: BTreeSet<(i64, i64)> = session.iter().map(|entry| (entry.table_id, entry.record_id)).collect();
    for (table, record) in records {
        for (limit, offset) in [(0, 0), (2, 1)] {
            assert_eq!(
                ok(file.session().record_history(table, record, limit, offset)),
                ok(file.list_record_history(table, record, limit, offset)),
                "{context}: record {record} of table {table}, limit {limit}, offset {offset}"
            );
        }
    }
}

/// After a write that changed the document: the change it reported names what changed, the
/// history it added is what changed in the records, and the index agrees.
fn followed(file: &TableFile, change: &kition_table_file::TableChange, context: &str) {
    if let Some((before, logged)) = last_checked(file) {
        common::change_names_what_changed(&before, file.index(), change, context);
        let history = file.session().history();
        common::history_follows(&before, file.index(), history.get(logged..).unwrap_or_default(), context);
    }
    agrees(file, context);
}

/// After a refused write: the index and the session's history are as they were.
fn unchanged(file: &TableFile, context: &str) {
    if let Some((before, logged)) = last_checked(file) {
        assert_eq!(index::dump(file.index()), index::dump(&before), "{context}: a refused write changed the index");
        assert_eq!(file.session().history().len(), logged, "{context}: a refused write added history");
    }
    agrees(file, context);
}

/// After a write: what it reported is what the index reported, and the checks of
/// [`followed`].
fn applied(file: &mut TableFile, context: &str) {
    let written = file.take_last_change();
    let indexed = file.take_index_change();
    assert!(written.is_some(), "{context}: no write");
    assert_eq!(indexed, written, "{context}: the write answered another change than the index reported");
    followed(file, &indexed.unwrap_or_default(), context);
}

/// A write that may be refused: checked when it was not.
fn attempt<T>(file: &mut TableFile, context: &str, write: impl FnOnce(&mut TableFile) -> kition_table_file::Result<T>) -> Option<T> {
    match write(file) {
        Ok(value) => {
            applied(file, context);
            Some(value)
        }
        Err(_) => {
            assert_eq!(file.take_index_change(), None, "{context}: a refused write reached the index");
            file.take_last_change();
            unchanged(file, context);
            None
        }
    }
}

/// A write that may be refused or may write nothing (a link removal naming no link, a copy of no
/// records): what it answered and what the index reported are the same either way.
fn attempt_quiet<T>(file: &mut TableFile, context: &str, write: impl FnOnce(&mut TableFile) -> kition_table_file::Result<T>) {
    let written = write(file).is_ok();
    let answered = file.take_last_change();
    let indexed = file.take_index_change();
    if written {
        assert_eq!(indexed, answered, "{context}: the write answered another change than the index reported");
        followed(file, &indexed.unwrap_or_default(), context);
    } else {
        assert_eq!(indexed, None, "{context}: a refused write reached the index");
        unchanged(file, context);
    }
}

/// A write of what the document already holds: accepted, and nothing is written.
fn held<T>(file: &mut TableFile, context: &str, write: impl FnOnce(&mut TableFile) -> kition_table_file::Result<T>) {
    assert!(write(file).is_ok(), "{context}: a write of what the document holds was refused");
    assert_eq!(file.take_last_change(), None, "{context}: a write of what the document holds wrote");
    assert_eq!(file.take_index_change(), None, "{context}: a write of what the document holds reached the index");
    unchanged(file, context);
}

fn undo(file: &mut TableFile, context: &str) -> bool {
    let (done, _) = ok(file.undo());
    applied(file, &format!("undo {context}"));
    done
}

fn redo(file: &mut TableFile, context: &str) -> bool {
    let (done, _) = ok(file.redo());
    applied(file, &format!("redo {context}"));
    done
}

/// Moves the item at `from` of an object's list to `to`, as one undo step.
fn move_item(file: &mut TableFile, owner: &ObjectId, list: &'static str, from: usize, to: usize) -> kition_table_file::Result<()> {
    file.transact_as(&person(), |tx| tx.list_move(owner, list, from, to).map_err(TableFileError::from)).map(|_| ())
}

fn table_object(file: &TableFile, table: i64) -> ObjectId {
    file.index().table_ids().object(table).cloned().unwrap_or_else(|| panic!("table {table} has no object"))
}

/// People and Tasks, Tasks linking to People with a lookup, a rollup and a formula, and records
/// linked; every write checked.
struct Rich {
    people: i64,
    tasks: i64,
    name: i64,
    age: i64,
    points: i64,
    owner: i64,
    who: i64,
}

fn rich(file: &mut TableFile) -> Rich {
    let people = ok(file.create_table(&table_spec(
        "People",
        vec![primary("Name"), field("Age", "number"), FieldSpec { options: json!({ "choices": ["Red", "Blue"] }), ..field("Team", "singleSelect") }],
    )));
    applied(file, "create People");
    let tasks = ok(file.create_table(&table_spec("Tasks", vec![primary("Title"), field("Points", "number")])));
    applied(file, "create Tasks");
    let people_fields = ok(file.list_fields(people.id));
    let tasks_fields = ok(file.list_fields(tasks.id));
    let (name, age) = (nth(&people_fields, 0).id, nth(&people_fields, 1).id);
    let points = nth(&tasks_fields, 1).id;
    let owner = ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "targetTable": people.id }), ..field("Owner", "linkToRecord") }));
    applied(file, "create a link field");
    let who =
        ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "linkField": owner.id, "targetField": name }), ..field("Who", "lookup") }));
    applied(file, "create a lookup");
    ok(file.create_field(
        tasks.id,
        &FieldSpec { options: json!({ "linkField": owner.id, "targetField": age, "aggregation": "sum" }), ..field("Ages", "rollup") },
    ));
    applied(file, "create a rollup");
    ok(file.create_field(tasks.id, &FieldSpec { formula: "{points} * 2".into(), ..field("Score", "formula") }));
    applied(file, "create a formula");
    let (folks, _) = ok(file.transact(&[TableOp::RecordsCreate {
        table_id: people.id,
        at: None,
        records: vec![object(json!({ "name": "Ann", "age": 3, "team": "Red" })), object(json!({ "name": "Ben", "age": 5 }))],
    }]));
    applied(file, "create people");
    let (work, _) = ok(file.transact(&[TableOp::RecordsCreate {
        table_id: tasks.id,
        at: None,
        records: vec![object(json!({ "title": "Go", "points": 1 })), object(json!({ "title": "Stop", "points": 2 }))],
    }]));
    applied(file, "create tasks");
    let records = ok(file.list_records(tasks.id));
    let id_of = |key: &str| records.iter().find(|record| record.row_key == key).map(|record| record.id).unwrap_or_default();
    ok(file.replace_record_links(tasks.id, id_of(&nth(&work, 0)), owner.id, &folks));
    applied(file, "link Go");
    ok(file.replace_record_links(tasks.id, id_of(&nth(&work, 1)), owner.id, &folks[1..]));
    applied(file, "link Stop");
    ok(file.transact(&[TableOp::CellsSet {
        table_id: people.id,
        records: vec![CellEdit { row_key: nth(&folks, 1), values: object(json!({ "age": 6 })) }],
    }]));
    applied(file, "a cell read through a link");
    Rich { people: people.id, tasks: tasks.id, name, age, points, owner: owner.id, who: who.id }
}

/// Undoes every step and redoes every step there is to redo, checking each.
fn undo_and_redo_everything(file: &mut TableFile, context: &str) {
    let mut steps = 0;
    while file.can_undo() {
        assert!(undo(file, &format!("{context}, step {steps}")));
        steps += 1;
    }
    // Every step undone is redone, and any undone before.
    let mut step = 0;
    while file.can_redo() {
        assert!(redo(file, &format!("{context}, step {step}")));
        step += 1;
    }
    assert!(step >= steps, "{context}: {step} steps redone of {steps} undone");
}

#[test]
fn table_edits_and_their_undo_apply_write_by_write() {
    let mut file = new_file();
    let d = rich(&mut file);
    let scratch = ok(file.create_table(&table_spec("Scratch", vec![primary("Name")])));
    applied(&mut file, "create a table");
    ok(file.update_table(scratch.id, &TablePatch { title: Some("Renamed".into()), description: Some("Words".into()), ..TablePatch::default() }));
    applied(&mut file, "rename a table");
    let base = file.base_object().cloned().unwrap_or_else(|| panic!("no base"));
    let count = file.index().tables().count();
    ok(move_item(&mut file, &base, "tables", count - 1, 0));
    applied(&mut file, "move the last table first");
    ok(file.update_table(d.tasks, &TablePatch { primary_field_id: Some(d.points), ..TablePatch::default() }));
    applied(&mut file, "a new primary field");

    // A table others link to: its links and the values read through them go, and come back
    // with the same ids.
    let people = table_object(&file, d.people);
    ok(file.delete_table(d.people));
    applied(&mut file, "delete a linked table");
    assert!(file.index().table(d.people).is_none(), "the deleted table is gone");
    assert!(undo(&mut file, "the delete"));
    assert_eq!(file.index().table_ids().id(&people), Some(d.people), "the restored table has its id");
    assert!(file.index().table(d.people).is_some(), "the restored table is live");
    assert!(file.index().field(d.name).is_some() && file.index().field(d.age).is_some(), "its fields keep their ids");
    assert!(redo(&mut file, "the delete"));
    assert!(undo(&mut file, "the delete again"));
    ok(file.delete_table(scratch.id));
    applied(&mut file, "delete an unlinked table");
    undo_and_redo_everything(&mut file, "tables");
}

#[test]
fn field_edits_and_their_undo_apply_write_by_write() {
    let mut file = new_file();
    let d = rich(&mut file);
    let notes = ok(file.create_field(d.tasks, &field("Notes", "text")));
    applied(&mut file, "create a field");
    ok(file.create_field(d.tasks, &FieldSpec { order: Some(1), ..field("Early", "number") }));
    applied(&mut file, "insert a field");
    ok(file.update_field(d.tasks, notes.id, &FieldPatch { title: Some("Remarks".into()), ..FieldPatch::default() }));
    applied(&mut file, "rename a field");
    ok(file.update_field(d.people, d.age, &FieldPatch { title: Some("Years".into()), ..FieldPatch::default() }));
    applied(&mut file, "rename a field a rollup reads");
    let score = ok(file.list_fields(d.tasks)).into_iter().find(|f| f.field_type == "formula").map(|f| f.id).unwrap_or_default();
    ok(file.update_field(d.tasks, score, &FieldPatch { formula: Some("{points} + 10".into()), ..FieldPatch::default() }));
    applied(&mut file, "change a formula");
    ok(file.update_field(d.tasks, notes.id, &FieldPatch { field_type: Some("number".into()), ..FieldPatch::default() }));
    applied(&mut file, "change a field's type");
    ok(file.transact(&[TableOp::FieldsMove { table_id: d.tasks, field_ids: vec![d.points], to_index: 0 }]));
    applied(&mut file, "move a field first");
    ok(file.transact(&[TableOp::FieldsMove { table_id: d.tasks, field_ids: vec![notes.id, d.who], to_index: 2 }]));
    applied(&mut file, "move two fields");
    let team = nth(&ok(file.list_fields(d.people)), 2).id;
    ok(file.update_field(d.people, team, &FieldPatch { is_primary: Some(true), ..FieldPatch::default() }));
    applied(&mut file, "make another field primary");

    ok(file.delete_field(d.people, d.age));
    applied(&mut file, "delete a field a rollup reads");
    assert!(undo(&mut file, "the field delete"));
    assert!(file.index().field(d.age).is_some(), "the restored field has its id");
    ok(file.delete_field(d.tasks, d.owner));
    applied(&mut file, "delete a link field");
    assert!(undo(&mut file, "the link field delete"));
    assert!(redo(&mut file, "the link field delete"));
    assert!(undo(&mut file, "the link field delete again"));
    undo_and_redo_everything(&mut file, "fields");
}

#[test]
fn view_edits_and_their_undo_apply_write_by_write() {
    let mut file = new_file();
    let d = rich(&mut file);
    let board = ok(file.create_view(d.tasks, &ViewSpec { title: "Board".into(), view_type: "kanban".into(), ..ViewSpec::default() }));
    applied(&mut file, "create a view");
    let extra = ok(file.create_view(d.tasks, &ViewSpec { title: "Extra".into(), ..ViewSpec::default() }));
    applied(&mut file, "create another view");
    ok(file.update_view(d.tasks, board.id, &ViewPatch { title: Some("Kanban".into()), ..ViewPatch::default() }));
    applied(&mut file, "rename a view");
    ok(file.update_view(d.tasks, extra.id, &ViewPatch { view_type: Some("gallery".into()), ..ViewPatch::default() }));
    applied(&mut file, "change a view's type");
    ok(file.upsert_view_field(board.id, d.points, &ViewFieldPatch { width: Some(260), visible: Some(false), ..ViewFieldPatch::default() }));
    applied(&mut file, "a column's width and visibility");
    ok(file.upsert_view_field(board.id, d.who, &ViewFieldPatch { frozen: Some(true), position: Some(2), ..ViewFieldPatch::default() }));
    applied(&mut file, "a column's place");
    let tasks = table_object(&file, d.tasks);
    ok(move_item(&mut file, &tasks, "views", 0, 2));
    applied(&mut file, "move a view");
    ok(file.update_field(d.tasks, d.who, &FieldPatch { title: Some("Whom".into()), ..FieldPatch::default() }));
    applied(&mut file, "rename a field a view lays out");
    ok(file.delete_field(d.tasks, d.points));
    applied(&mut file, "delete a field a view lays out");
    assert!(undo(&mut file, "the field delete"));
    ok(file.delete_view(d.tasks, board.id));
    applied(&mut file, "delete a view");
    assert!(file.index().view(board.id).is_none(), "the deleted view is gone");
    assert!(undo(&mut file, "the view delete"));
    assert!(file.index().view(board.id).is_some(), "the restored view has its id");
    assert!(redo(&mut file, "the view delete"));
    undo_and_redo_everything(&mut file, "views");
}

/// A peer of `file`: a copy of its KDM state on its own line of changes.
fn peer_of(file: &TableFile) -> TableFile {
    let mut peer = ok(TableFile::create_from_kdm_state_in_memory(&ok(file.export_kdm_state_changes(&Version::empty()))));
    peer.set_origin(Origin::person("user:peer"));
    peer
}

/// Takes in everything `from` has.
fn import(into: &mut TableFile, from: &TableFile, context: &str) {
    ok(into.import_kdm_state_changes(&ok(from.export_kdm_state_changes(&Version::empty()))));
    applied(into, context);
}

/// Takes in what `from` has that `into` lacks: the changes since `into`'s version, so two
/// KDM states that both edited exchange changes rather than snapshots.
fn import_since(into: &mut TableFile, from: &TableFile, context: &str) {
    ok(into.import_kdm_state_changes(&ok(from.export_kdm_state_changes(&into.kdm_state().version()))));
    applied(into, context);
}

#[test]
fn a_peers_structural_edits_apply_write_by_write() {
    let mut file = new_file();
    let d = rich(&mut file);
    let mut peer = peer_of(&file);
    let object_of = |file: &TableFile, peer: &TableFile, table: i64| peer.index().table_ids().id(&table_object(file, table)).unwrap_or_default();
    let peer_tasks = object_of(&file, &peer, d.tasks);
    let peer_people = object_of(&file, &peer, d.people);

    ok(peer.create_table(&table_spec("Theirs", vec![primary("Name"), field("Size", "number")])));
    import(&mut file, &peer, "a peer's new table");
    ok(peer.create_field(peer_tasks, &field("Due", "date")));
    import(&mut file, &peer, "a peer's new field");
    let peer_fields = ok(peer.list_fields(peer_tasks));
    let peer_points = peer_fields.iter().find(|f| f.name == "points").map(|f| f.id).unwrap_or_default();
    ok(peer.update_field(peer_tasks, peer_points, &FieldPatch { title: Some("Effort".into()), ..FieldPatch::default() }));
    import(&mut file, &peer, "a peer's renamed field");
    ok(peer.transact(&[TableOp::FieldsMove { table_id: peer_tasks, field_ids: vec![peer_points], to_index: 0 }]));
    import(&mut file, &peer, "a peer's moved field");
    ok(peer.create_view(peer_tasks, &ViewSpec { title: "Theirs".into(), ..ViewSpec::default() }));
    import(&mut file, &peer, "a peer's new view");
    ok(peer.update_table(peer_people, &TablePatch { title: Some("Folks".into()), ..TablePatch::default() }));
    import(&mut file, &peer, "a peer's renamed table");
    ok(peer.delete_table(peer_people));
    import(&mut file, &peer, "a peer's deleted table");
    assert!(file.index().table(d.people).is_none());
    assert!(peer.undo().map(|(done, _)| done).unwrap_or(false));
    import(&mut file, &peer, "a peer's undone delete");
    assert!(file.index().table(d.people).is_some(), "the table a peer restored has its id");

    // Both sides edit, then each takes the other's.
    ok(file.create_field(d.people, &field("Mine", "text")));
    applied(&mut file, "a local field");
    ok(peer.create_field(peer_people, &field("Mine", "text")));
    import(&mut file, &peer, "a peer's field of the same name");
    import(&mut peer, &file, "the local edits at the peer");
    agrees(&peer, "the peer");
}

/// The row keys of a table's live records, in order.
fn keys(file: &TableFile, table: i64) -> Vec<String> {
    file.index().records(table).map(|row| row.key.to_string()).collect()
}

fn record_id(file: &TableFile, key: &str) -> i64 {
    file.index().record_ids().id(&ObjectId::from_string(key.to_owned())).unwrap_or_else(|| panic!("record {key} has no id"))
}

/// Sets cells (and links, through link fields' cells) of one record.
fn set_cells(file: &mut TableFile, table: i64, key: &str, values: Value, context: &str) {
    let edit = CellEdit { row_key: key.to_owned(), values: object(values) };
    ok(file.transact(&[TableOp::CellsSet { table_id: table, records: vec![edit] }]));
    applied(file, context);
}

/// The fields `rich` lacks that derivation reads: a count, a single-target link and a lookup
/// through it, a formula reading a rollup, a formula of People, a long text and a multi select.
struct Derived {
    lead: Field,
    notes: Field,
    tags: Field,
}

fn derived_fields(file: &mut TableFile, d: &Rich) -> Derived {
    ok(file.create_field(
        d.tasks,
        &FieldSpec { options: json!({ "linkField": d.owner, "targetField": d.name, "aggregation": "count" }), ..field("Owners", "rollup") },
    ));
    applied(file, "create a count");
    let lead = ok(file
        .create_field(d.tasks, &FieldSpec { options: json!({ "targetTable": d.people, "allowMultiple": false }), ..field("Lead", "linkToRecord") }));
    applied(file, "create a single-target link field");
    ok(file.create_field(d.tasks, &FieldSpec { options: json!({ "linkField": lead.id, "targetField": d.age }), ..field("Years", "lookup") }));
    applied(file, "create a lookup through it");
    ok(file.create_field(d.tasks, &FieldSpec { formula: "{ages} + {points}".into(), ..field("Total", "formula") }));
    applied(file, "create a formula reading a rollup");
    ok(file.create_field(d.people, &FieldSpec { formula: "{age} + 1".into(), ..field("Next", "formula") }));
    applied(file, "create a formula of People");
    let notes = ok(file.create_field(d.tasks, &field("Notes", "longText")));
    applied(file, "create a long text");
    let tags = ok(file.create_field(d.people, &FieldSpec { options: json!({ "choices": ["x", "y", "z"] }), ..field("Tags", "multiSelect") }));
    applied(file, "create a multi select");
    Derived { lead, notes, tags }
}

#[test]
fn record_and_link_edits_and_their_undo_apply_write_by_write() {
    let mut file = new_file();
    let d = rich(&mut file);
    let x = derived_fields(&mut file, &d);
    let people = keys(&file, d.people);
    let tasks = keys(&file, d.tasks);
    let (ann, ben) = (nth(&people, 0), nth(&people, 1));
    let (go, stop) = (nth(&tasks, 0), nth(&tasks, 1));

    // Cells of every kind derivation reads.
    set_cells(&mut file, d.people, &ann, json!({ "name": "Anna" }), "a primary cell chips and lookups show");
    set_cells(&mut file, d.people, &ben, json!({ "age": 9 }), "a cell a rollup, a lookup and a formula read");
    set_cells(&mut file, d.people, &ann, json!({ "team": "Blue" }), "a single select");
    set_cells(&mut file, d.people, &ann, json!({ x.tags.name.clone(): ["x", "z"] }), "a multi select");
    set_cells(&mut file, d.tasks, &go, json!({ "points": 7 }), "a cell formulas read");
    set_cells(&mut file, d.tasks, &go, json!({ x.notes.name.clone(): "long words" }), "a long text");
    set_cells(&mut file, d.tasks, &go, json!({ x.notes.name.clone(): "long words, more" }), "a long text again");
    set_cells(&mut file, d.tasks, &go, json!({ x.notes.name.clone(): null }), "a long text cleared");
    set_cells(&mut file, d.people, &ann, json!({ "name": null, "age": null }), "cells cleared");

    // Links through cells and through the link calls.
    set_cells(&mut file, d.tasks, &stop, json!({ "owner": [ben.clone(), ann.clone()] }), "a multi link set through its cell");
    set_cells(&mut file, d.tasks, &stop, json!({ x.lead.name.clone(): [ann.clone()] }), "a single link");
    set_cells(&mut file, d.tasks, &stop, json!({ x.lead.name.clone(): [ben.clone()] }), "a single link replaced");
    set_cells(&mut file, d.tasks, &stop, json!({ "owner": null }), "links cleared");
    let stop_id = record_id(&file, &stop);
    ok(file.replace_record_links(d.tasks, stop_id, d.owner, &[ann.clone(), ben.clone()]));
    applied(&mut file, "links replaced");
    ok(file.replace_record_links(d.tasks, stop_id, d.owner, &[ben.clone(), ann.clone()]));
    applied(&mut file, "links reordered");
    ok(file.delete_record_links(d.tasks, stop_id, d.owner, std::slice::from_ref(&ann)));
    applied(&mut file, "a link removed");
    let go_id = record_id(&file, &go);
    ok(file.update_record(d.tasks, go_id, &object(json!({ "points": 11, "owner": [ann.clone()] })), Some(1)));
    applied(&mut file, "a record's cells and links written and the record moved");

    // Records created with values and links, at a place; a pasted block.
    let (created, _) = ok(file.transact(&[TableOp::RecordsCreate {
        table_id: d.tasks,
        at: Some(CreateAt::Before(go.clone())),
        records: vec![object(json!({ "title": "New", "points": 3, "owner": [ann.clone(), ben.clone()] })), object(json!({ "title": "Two" }))],
    }]));
    applied(&mut file, "records created before another, with links");
    let tasks = keys(&file, d.tasks);
    let paste: Vec<CellEdit> = tasks
        .iter()
        .enumerate()
        .map(|(at, key)| CellEdit {
            row_key: key.clone(),
            values: object(json!({ "title": format!("P{at}"), "points": at, "owner": [ben.clone()] })),
        })
        .collect();
    ok(file.transact(&[TableOp::CellsSet { table_id: d.tasks, records: paste }]));
    applied(&mut file, "a pasted block with links");
    ok(file.transact(&[TableOp::RecordsMove { table_id: d.tasks, row_keys: vec![nth(&tasks, 0), nth(&tasks, 2)], before: None }]));
    applied(&mut file, "records moved last");

    // A record others link to is deleted: their links, lookups, rollups and counts change, and
    // come back with the undo.
    let ben_id = record_id(&file, &ben);
    assert!(file.index().links_to(ben_id).count() > 0, "Ben is linked to");
    ok(file.transact(&[TableOp::RecordsDelete { table_id: d.people, row_keys: vec![ben.clone()] }]));
    applied(&mut file, "a linked record deleted");
    assert!(file.index().links().all(|link| link.to != ben_id), "no link shows the deleted record");
    assert!(undo(&mut file, "the linked record's delete"));
    assert!(file.index().record(ben_id).is_some_and(|row| row.key.to_string() == ben), "the restored record has its id");
    assert!(file.index().links_to(ben_id).count() > 0, "the restored record's links are back");
    assert!(redo(&mut file, "the linked record's delete"));
    assert!(undo(&mut file, "the linked record's delete again"));

    // A record deleted and restored, copied, and deleted in bulk.
    let first = nth(&created, 0);
    let first_id = record_id(&file, &first);
    ok(file.delete_record(d.tasks, first_id));
    applied(&mut file, "a record deleted");
    let (entries, total) = ok(file.session().record_history(d.tasks, first_id, 1, 0));
    assert!(total >= 2 && entries.first().is_some_and(|entry| entry.action == "delete"), "the session tells the delete last: {entries:?}");
    assert!(undo(&mut file, "the record's delete"));
    assert!(file.index().record(first_id).is_some(), "the restored record has its id");
    let tasks = keys(&file, d.tasks);
    ok(file.bulk_copy_records(d.tasks, &tasks[..2], 2));
    applied(&mut file, "records copied");
    ok(file.bulk_delete_records(d.tasks, &tasks[1..3]));
    applied(&mut file, "records deleted in bulk");

    let (entries, _) = ok(file.session().record_history(d.people, record_id(&file, &ann), 0, 0));
    assert!(entries.iter().any(|entry| entry.action == "update" && entry.field_id == Some(d.name)), "the session tells Ann's renames: {entries:?}");
    assert!(file.session().record_history(0, 1, 0, 0).is_err() && file.list_record_history(0, 1, 0, 0).is_err(), "both refuse no table");
    undo_and_redo_everything(&mut file, "records and links");
}

#[test]
fn a_peers_record_and_link_edits_apply_write_by_write() {
    // Two KDM states joined from one export, as a relay's peers are: each sends the other what it
    // lacks, both ways.
    let mut origin = new_file();
    let d = rich(&mut origin);
    derived_fields(&mut origin, &d);
    let everything = ok(origin.export_kdm_state_changes(&Version::empty()));
    let join = |principal: &str| {
        let mut joined = ok(TableFile::create_from_kdm_state_in_memory(&everything));
        joined.set_origin(Origin::person(principal));
        agrees(&joined, principal);
        joined
    };
    let (mut file, mut peer) = (join("user:test"), join("user:peer"));
    let people = keys(&origin, d.people);
    let tasks = keys(&origin, d.tasks);
    let (ann, ben) = (nth(&people, 0), nth(&people, 1));
    let (go, stop) = (nth(&tasks, 0), nth(&tasks, 1));
    let id_in = |file: &TableFile, table: i64| file.index().table_ids().id(&table_object(&origin, table)).unwrap_or_default();
    let (peer_people, peer_tasks) = (id_in(&peer, d.people), id_in(&peer, d.tasks));
    let (local_people, local_tasks) = (id_in(&file, d.people), id_in(&file, d.tasks));

    set_cells(&mut peer, peer_people, &ann, json!({ "name": "Annie", "age": 4 }), "at the peer");
    import_since(&mut file, &peer, "a peer's cells read through links");
    set_cells(&mut peer, peer_tasks, &stop, json!({ "owner": [ann.clone(), ben.clone()], "points": 5 }), "at the peer");
    import_since(&mut file, &peer, "a peer's links and cells");
    ok(peer.transact(&[TableOp::RecordsCreate {
        table_id: peer_tasks,
        at: Some(CreateAt::After(go.clone())),
        records: vec![object(json!({ "title": "Theirs", "owner": [ben.clone()] }))],
    }]));
    applied(&mut peer, "a new record with a link, at the peer");
    import_since(&mut file, &peer, "a peer's new record with a link");

    // One line of changes, as a relay orders them: this file links to Ben and edits him, the peer
    // takes that and deletes Ben, this file takes the delete, and then the peer's undo of it.
    set_cells(&mut file, local_tasks, &go, json!({ "owner": [ben.clone()] }), "a local link to a record the peer deletes");
    set_cells(&mut file, local_people, &ben, json!({ "age": 12 }), "a local edit of a record the peer deletes");
    import_since(&mut peer, &file, "the local edits at the peer");
    ok(peer.transact(&[TableOp::RecordsDelete { table_id: peer_people, row_keys: vec![ben.clone()] }]));
    applied(&mut peer, "a linked record deleted, at the peer");
    import_since(&mut file, &peer, "the peer's delete of a linked record");
    agrees(&peer, "the peer");
    assert!(undo(&mut peer, "the peer's delete"));
    import_since(&mut file, &peer, "a peer's undone delete");
    undo_and_redo_everything(&mut file, "after a peer's record edits");
}

/// Random structural edits, with records and a peer's edits among them; every write checked.
#[test]
fn random_structural_edits_apply_write_by_write() {
    for seed in 1..=4 {
        run_random(seed, 60, 20);
    }
}

/// Random edits as above, and record and link edits among them (`ops` 20 and up): records
/// deleted, links set, removed and replaced, pastes, moves, copies, records created with values,
/// number cells formulas and rollups read, new lookups and rollups; the peer edits records too.
#[test]
fn random_record_and_link_edits_apply_write_by_write() {
    for seed in 1..=4 {
        run_random(seed, 80, 30);
    }
}

/// Runs `steps` random edits of `ops` kinds (20: the structural ones and a few record edits; up
/// to 30: record and link edits too).
fn run_random(seed: u64, steps: usize, ops: usize) {
    let mut rng = Rng::new(seed);
    let mut file = new_file();
    rich(&mut file);
    let mut peer = peer_of(&file);
    for step in 0..steps {
        let tables: Vec<i64> = file.index().tables().map(|row| row.id).collect();
        let table = nth(&tables, rng.below(tables.len()));
        let fields: Vec<(i64, String, bool)> =
            file.index().fields(table).map(|row| (row.id(), row.field.name.clone(), row.field.is_primary)).collect();
        let views: Vec<i64> = file.index().views(table).map(|row| row.id).collect();
        let records: Vec<String> = file.index().records(table).map(|row| row.key.to_string()).collect();
        let table_object = table_object(&file, table);
        let context = format!("seed {seed}, step {step}");
        let op = rng.below(ops);
        let context = format!("{context}, op {op}");
        match op {
            0 => {
                attempt(&mut file, &context, |file| file_create_table(file, step));
            }
            1 => {
                let patch = TablePatch { title: Some(format!("T{step}")), ..TablePatch::default() };
                attempt(&mut file, &context, |file| file.update_table(table, &patch).map(|_| ()));
            }
            2 => {
                let base = file.base_object().cloned().unwrap_or_else(|| panic!("no base"));
                let (from, to) = (rng.below(tables.len()), rng.below(tables.len()));
                attempt(&mut file, &context, |file| move_item(file, &base, "tables", from, to));
            }
            3 if tables.len() > 1 => {
                attempt(&mut file, &context, |file| file.delete_table(table));
            }
            4 | 5 => {
                let spec = match rng.below(4) {
                    0 => field(&format!("F{step}"), "text"),
                    1 => field(&format!("F{step}"), "number"),
                    2 => {
                        let named = fields.get(rng.below(fields.len().max(1))).map(|(_, name, _)| name.clone()).unwrap_or_default();
                        FieldSpec { formula: format!("{{{named}}}"), ..field(&format!("F{step}"), "formula") }
                    }
                    _ => {
                        let target = nth(&tables, rng.below(tables.len()));
                        FieldSpec { options: json!({ "targetTable": target }), ..field(&format!("F{step}"), "linkToRecord") }
                    }
                };
                let at = rng.below(3);
                let spec = FieldSpec { order: (at == 0).then_some(1), ..spec };
                attempt(&mut file, &context, |file| file.create_field(table, &spec).map(|_| ()));
            }
            6 if !fields.is_empty() => {
                let (id, _, _) = nth(&fields, rng.below(fields.len()));
                let patch = FieldPatch { title: Some(format!("R{step}")), ..FieldPatch::default() };
                attempt(&mut file, &context, |file| file.update_field(table, id, &patch).map(|_| ()));
            }
            7 if !fields.is_empty() => {
                let (id, _, _) = nth(&fields, rng.below(fields.len()));
                let op = TableOp::FieldsMove { table_id: table, field_ids: vec![id], to_index: rng.below(fields.len()) };
                attempt(&mut file, &context, |file| file.transact(&[op]).map(|_| ()));
            }
            8 if fields.len() > 1 => {
                let (id, _, primary) = nth(&fields, rng.below(fields.len()));
                if !primary {
                    attempt(&mut file, &context, |file| file.delete_field(table, id));
                }
            }
            9 => {
                let spec = ViewSpec { title: format!("V{step}"), ..ViewSpec::default() };
                attempt(&mut file, &context, |file| file.create_view(table, &spec).map(|_| ()));
            }
            10 if !views.is_empty() => {
                let patch = ViewPatch { title: Some(format!("W{step}")), ..ViewPatch::default() };
                attempt(&mut file, &context, |file| file.update_view(table, nth(&views, rng.below(views.len())), &patch).map(|_| ()));
            }
            11 if !views.is_empty() => {
                let (from, to) = (rng.below(views.len()), rng.below(views.len()));
                attempt(&mut file, &context, |file| move_item(file, &table_object, "views", from, to));
            }
            12 if !views.is_empty() && !fields.is_empty() => {
                let (id, _, _) = nth(&fields, rng.below(fields.len()));
                // A width and a visibility are two writes (the width is no undo step): each is
                // checked with the change it reported. The random draws keep their order. A
                // visibility the column already has writes nothing.
                let width = ViewFieldPatch { width: Some(100 + i64::try_from(step).unwrap_or_default()), ..ViewFieldPatch::default() };
                let shown = rng.below(2) == 0;
                let visible = ViewFieldPatch { visible: Some(shown), ..ViewFieldPatch::default() };
                let view = nth(&views, rng.below(views.len()));
                attempt(&mut file, &context, |file| file.upsert_view_field(view, id, &width).map(|_| ()));
                let (was_shown, _, _, _) = file.index().read_view_field(view, id);
                if shown == was_shown {
                    held(&mut file, &context, |file| file.upsert_view_field(view, id, &visible).map(|_| ()));
                } else {
                    attempt(&mut file, &context, |file| file.upsert_view_field(view, id, &visible).map(|_| ()));
                }
            }
            13 if views.len() > 1 => {
                attempt(&mut file, &context, |file| file.delete_view(table, nth(&views, rng.below(views.len()))));
            }
            14 | 15 => {
                undo(&mut file, &context);
            }
            16 => {
                redo(&mut file, &context);
            }
            17 => {
                let op = TableOp::RecordsCreate { table_id: table, at: None, records: vec![Map::new()] };
                attempt(&mut file, &context, |file| file.transact(&[op]).map(|_| ()));
            }
            18 if !records.is_empty() && !fields.is_empty() => {
                let (_, name, _) = nth(&fields, rng.below(fields.len()));
                let edit = CellEdit { row_key: nth(&records, rng.below(records.len())), values: object(json!({ name: format!("v{step}") })) };
                attempt(&mut file, &context, |file| file.transact(&[TableOp::CellsSet { table_id: table, records: vec![edit] }]).map(|_| ()));
            }
            19 => {
                // The peer takes what this file has, makes a structural edit, and is taken in.
                import(&mut peer, &file, &format!("{context}, at the peer"));
                let peer_tables: Vec<i64> = peer.index().tables().map(|row| row.id).collect();
                let peer_table = nth(&peer_tables, rng.below(peer_tables.len()));
                let peer_records: Vec<String> = peer.index().records(peer_table).map(|row| row.key.to_string()).collect();
                // The peer's own write is checked like any other, so the next import at the peer
                // is checked with the change it reported alone.
                let choice = rng.below(if ops > 20 { 5 } else { 3 });
                let edit = attempt(&mut peer, &format!("{context}, the peer's edit"), |peer| match choice {
                    0 => peer.create_field(peer_table, &field(&format!("P{step}"), "text")).map(|_| ()),
                    1 => peer.update_table(peer_table, &TablePatch { title: Some(format!("P{step}")), ..TablePatch::default() }).map(|_| ()),
                    2 => peer.create_view(peer_table, &ViewSpec { title: format!("P{step}"), ..ViewSpec::default() }).map(|_| ()),
                    3 if !peer_records.is_empty() => {
                        let doomed = nth(&peer_records, rng.below(peer_records.len()));
                        peer.transact(&[TableOp::RecordsDelete { table_id: peer_table, row_keys: vec![doomed] }]).map(|_| ())
                    }
                    _ => {
                        let name = peer.index().fields(peer_table).next().map(|row| row.field.name.clone()).unwrap_or_default();
                        let records = vec![object(json!({ name: format!("p{step}") }))];
                        peer.transact(&[TableOp::RecordsCreate { table_id: peer_table, at: None, records }]).map(|_| ())
                    }
                });
                if edit.is_some() {
                    import(&mut file, &peer, &format!("{context}, from the peer"));
                }
            }
            20.. => record_op(&mut file, &mut rng, op, table, step, &context),
            _ => {}
        }
    }
}

/// A random record or link edit of `table` (see [`run_random`]).
fn record_op(file: &mut TableFile, rng: &mut Rng, op: usize, table: i64, step: usize, context: &str) {
    let records: Vec<String> = file.index().records(table).map(|row| row.key.to_string()).collect();
    let fields: Vec<(i64, String, String, i64)> = file
        .index()
        .fields(table)
        .map(|row| {
            let target = row.field.options.get("targetTable").and_then(Value::as_i64).unwrap_or_default();
            (row.id(), row.field.name.clone(), row.field.field_type.clone(), target)
        })
        .collect();
    let links: Vec<&(i64, String, String, i64)> = fields.iter().filter(|(_, _, ty, _)| ty == "linkToRecord").collect();
    let plain: Vec<&(i64, String, String, i64)> = fields.iter().filter(|(_, _, ty, _)| ty == "text" || ty == "number").collect();
    let pick = |rng: &mut Rng, keys: &[String]| -> Vec<String> {
        let count = rng.below(3);
        (0..count).filter(|_| !keys.is_empty()).map(|_| nth(keys, rng.below(keys.len()))).collect()
    };
    let step_number = i64::try_from(step).unwrap_or_default();
    match op {
        20 if !records.is_empty() => {
            let doomed: Vec<String> = (0..1 + rng.below(2)).map(|_| nth(&records, rng.below(records.len()))).collect();
            attempt(file, context, |file| file.transact(&[TableOp::RecordsDelete { table_id: table, row_keys: doomed }]).map(|_| ()));
        }
        21 | 22 if !records.is_empty() && !links.is_empty() => {
            let (_, name, _, target) = nth(&links, rng.below(links.len())).clone();
            let targets: Vec<String> = file.index().records(target).map(|row| row.key.to_string()).collect();
            let chosen = pick(rng, &targets);
            let value = if chosen.is_empty() && rng.below(2) == 0 { Value::Null } else { json!(chosen) };
            let edit = CellEdit { row_key: nth(&records, rng.below(records.len())), values: object(json!({ name: value })) };
            attempt(file, context, |file| file.transact(&[TableOp::CellsSet { table_id: table, records: vec![edit] }]).map(|_| ()));
        }
        23 if !records.is_empty() && !plain.is_empty() => {
            // A pasted block: up to four records by up to two fields.
            let start = rng.below(records.len());
            let columns: Vec<&(i64, String, String, i64)> = (0..1 + rng.below(2)).map(|_| nth(&plain, rng.below(plain.len()))).collect();
            let edits: Vec<CellEdit> = records
                .iter()
                .skip(start)
                .take(4)
                .enumerate()
                .map(|(row, key)| {
                    let values = columns
                        .iter()
                        .map(|(_, name, ty, _)| {
                            let value = if ty == "number" {
                                json!(step_number * 10 + i64::try_from(row).unwrap_or_default())
                            } else {
                                json!(format!("p{step}-{row}"))
                            };
                            (name.clone(), value)
                        })
                        .collect();
                    CellEdit { row_key: key.clone(), values }
                })
                .collect();
            attempt(file, context, |file| file.transact(&[TableOp::CellsSet { table_id: table, records: edits }]).map(|_| ()));
        }
        24 if records.len() > 1 => {
            let moved = vec![nth(&records, rng.below(records.len()))];
            let before = (rng.below(3) != 0).then(|| nth(&records, rng.below(records.len())));
            attempt(file, context, |file| file.transact(&[TableOp::RecordsMove { table_id: table, row_keys: moved, before }]).map(|_| ()));
        }
        25 if !records.is_empty() => {
            let copied = pick(rng, &records);
            let position = i64::try_from(rng.below(records.len() + 1)).unwrap_or_default();
            attempt_quiet(file, context, |file| file.bulk_copy_records(table, &copied, position).map(|_| ()));
        }
        26 if !links.is_empty() => {
            // A lookup or a rollup through one of the table's links.
            let (link, _, _, target) = nth(&links, rng.below(links.len())).clone();
            let read: Vec<i64> = file.index().fields(target).map(|row| row.id()).collect();
            let Some(read) = read.get(rng.below(read.len().max(1))).copied() else { return };
            let spec = match rng.below(3) {
                0 => FieldSpec { options: json!({ "linkField": link, "targetField": read }), ..field(&format!("L{step}"), "lookup") },
                1 => FieldSpec {
                    options: json!({ "linkField": link, "targetField": read, "aggregation": "count" }),
                    ..field(&format!("C{step}"), "rollup")
                },
                _ => FieldSpec {
                    options: json!({ "linkField": link, "targetField": read, "aggregation": "sum" }),
                    ..field(&format!("S{step}"), "rollup")
                },
            };
            attempt(file, context, |file| file.create_field(table, &spec).map(|_| ()));
        }
        27 if !records.is_empty() && !links.is_empty() => {
            let (link, _, _, target) = nth(&links, rng.below(links.len())).clone();
            let targets: Vec<String> = file.index().records(target).map(|row| row.key.to_string()).collect();
            let from = file.index().record_ids().id(&ObjectId::from_string(nth(&records, rng.below(records.len())))).unwrap_or_default();
            let chosen = pick(rng, &targets);
            if rng.below(2) == 0 {
                attempt_quiet(file, context, |file| file.replace_record_links(table, from, link, &chosen).map(|_| ()));
            } else {
                attempt_quiet(file, context, |file| file.delete_record_links(table, from, link, &chosen));
            }
        }
        28 => {
            let values: Map<String, Value> = plain
                .iter()
                .filter(|_| rng.below(2) == 0)
                .map(|(_, name, ty, _)| (name.clone(), if ty == "number" { json!(step_number) } else { json!(format!("c{step}")) }))
                .collect();
            let at = match records.len() {
                0 => None,
                count => match rng.below(3) {
                    0 => Some(CreateAt::Before(nth(&records, rng.below(count)))),
                    1 => Some(CreateAt::After(nth(&records, rng.below(count)))),
                    _ => None,
                },
            };
            attempt(file, context, |file| file.transact(&[TableOp::RecordsCreate { table_id: table, at, records: vec![values] }]).map(|_| ()));
        }
        29 if !records.is_empty() => {
            let numbers: Vec<&(i64, String, String, i64)> = plain.iter().copied().filter(|(_, _, ty, _)| ty == "number").collect();
            if numbers.is_empty() {
                return;
            }
            let (_, name, _, _) = nth(&numbers, rng.below(numbers.len())).clone();
            let edit = CellEdit { row_key: nth(&records, rng.below(records.len())), values: object(json!({ name: step_number })) };
            attempt(file, context, |file| file.transact(&[TableOp::CellsSet { table_id: table, records: vec![edit] }]).map(|_| ()));
        }
        _ => {}
    }
}

fn file_create_table(file: &mut TableFile, step: usize) -> kition_table_file::Result<()> {
    file.create_table(&table_spec(&format!("N{step}"), vec![primary("Name"), field("Num", "number")])).map(|_| ())
}
