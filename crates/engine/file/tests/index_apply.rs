//! `Index::apply` against the relational projection (plan 2026-12-06-table-no-sqlite, stage 6a).
//!
//! A `TableFile` applies every write to its relational projection and to its index. After each
//! write the change the index reports must be the projection's, and the index must hold exactly
//! what the projection holds (`index::dump` against `index::file_sql_dump`, line for line): ids,
//! rows, positions, record values (derived ones included), links and the field dependency graph.
//! Tables, fields and views are created, renamed, moved and deleted, undone and redone, and taken
//! in from a peer; a deleted object gets its id back when an undo restores it (plan D7).

use kition_kdm::testing::Rng;
use kition_kdm::{ObjectId, Origin, Version};
use kition_table_file::index;
use kition_table_file::{
    CellEdit, CreateOptions, FieldPatch, FieldSpec, TableFile, TableFileError, TableOp, TablePatch, TableSpec, ViewFieldPatch, ViewPatch, ViewSpec,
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

/// Fails with the first line where the index and the projection differ.
fn agrees(file: &TableFile, context: &str) {
    let indexed = index::dump(file.index());
    let projected = ok(index::file_sql_dump(file));
    if indexed != projected {
        let mismatch =
            indexed.lines().zip(projected.lines()).position(|(a, b)| a != b).unwrap_or(indexed.lines().count().min(projected.lines().count()));
        panic!(
            "{context}: the index differs from the projection at line {mismatch}\n index: {:?}\n  sql: {:?}\n\nindex dump:\n{indexed}\nsql dump:\n{projected}",
            indexed.lines().nth(mismatch),
            projected.lines().nth(mismatch),
        );
    }
}

/// After a write: the index reported the projection's change, and holds what it holds.
fn applied(file: &mut TableFile, context: &str) {
    let projected = file.take_last_change();
    let indexed = file.take_index_change();
    assert!(projected.is_some(), "{context}: no write");
    assert_eq!(indexed, projected, "{context}: the index reported another change than the projection");
    agrees(file, context);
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
            agrees(file, context);
            None
        }
    }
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
        vec![primary("Name"), field("Age", "number"), FieldSpec { options: json!({ "choices": ["Red", "Blue"] }), ..field("Team", "single_select") }],
    )));
    applied(file, "create People");
    let tasks = ok(file.create_table(&table_spec("Tasks", vec![primary("Title"), field("Points", "number")])));
    applied(file, "create Tasks");
    let people_fields = ok(file.list_fields(people.id));
    let tasks_fields = ok(file.list_fields(tasks.id));
    let (name, age) = (nth(&people_fields, 0).id, nth(&people_fields, 1).id);
    let points = nth(&tasks_fields, 1).id;
    let owner = ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "target_table_id": people.id }), ..field("Owner", "link_to_record") }));
    applied(file, "create a link field");
    let who =
        ok(file
            .create_field(tasks.id, &FieldSpec { options: json!({ "link_field_id": owner.id, "target_field_id": name }), ..field("Who", "lookup") }));
    applied(file, "create a lookup");
    ok(file.create_field(
        tasks.id,
        &FieldSpec { options: json!({ "link_field_id": owner.id, "target_field_id": age, "aggregation": "sum" }), ..field("Ages", "rollup") },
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
fn table_edits_and_their_undo_apply_as_projected() {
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
fn field_edits_and_their_undo_apply_as_projected() {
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
fn view_edits_and_their_undo_apply_as_projected() {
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

/// A peer of `file`: a copy of its replica on its own line of changes.
fn peer_of(file: &TableFile) -> TableFile {
    let mut peer = ok(TableFile::create_from_replica_in_memory(&ok(file.export_replica_changes(&Version::empty()))));
    peer.set_origin(Origin::person("user:peer"));
    peer
}

/// Takes in everything `from` has.
fn import(into: &mut TableFile, from: &TableFile, context: &str) {
    ok(into.import_replica_changes(&ok(from.export_replica_changes(&Version::empty()))));
    applied(into, context);
}

#[test]
fn a_peers_structural_edits_apply_as_projected() {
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

/// Random structural edits, with records and a peer's edits among them; every write checked.
#[test]
fn random_structural_edits_apply_as_projected() {
    for seed in 1..=4 {
        run_random(seed, 60);
    }
}

fn run_random(seed: u64, steps: usize) {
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
        let op = rng.below(20);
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
                        FieldSpec { options: json!({ "target_table_id": target }), ..field(&format!("F{step}"), "link_to_record") }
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
                let patch = ViewFieldPatch {
                    width: Some(100 + i64::try_from(step).unwrap_or_default()),
                    visible: Some(rng.below(2) == 0),
                    ..ViewFieldPatch::default()
                };
                attempt(&mut file, &context, |file| file.upsert_view_field(nth(&views, rng.below(views.len())), id, &patch).map(|_| ()));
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
                let edit = match rng.below(3) {
                    0 => peer.create_field(peer_table, &field(&format!("P{step}"), "text")).map(|_| ()),
                    1 => peer.update_table(peer_table, &TablePatch { title: Some(format!("P{step}")), ..TablePatch::default() }).map(|_| ()),
                    _ => peer.create_view(peer_table, &ViewSpec { title: format!("P{step}"), ..ViewSpec::default() }).map(|_| ()),
                };
                if edit.is_ok() {
                    import(&mut file, &peer, &format!("{context}, from the peer"));
                }
            }
            _ => {}
        }
    }
}

fn file_create_table(file: &mut TableFile, step: usize) -> kition_table_file::Result<()> {
    file.create_table(&table_spec(&format!("N{step}"), vec![primary("Name"), field("Num", "number")])).map(|_| ())
}
