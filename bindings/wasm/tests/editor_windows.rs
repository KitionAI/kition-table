//! The editor's integer addresses hold the window of their place in its list (what a write by an
//! integer lands on is whatever is at that place when it runs), and the same call by stable id
//! holds no window. An agent names every object by its typed id, so these windows are the editor's
//! own path only: the tests that checked them through a host as an agent
//! (`apps/kition-table/tests/outside`: `id_windows`, `prefix_windows`, `inline_seeds`,
//! `handler_dependencies::numeric_link_targets_hold_their_local_window`, the integer rows of
//! `write_addresses::address_matrix`) now check that an agent's call in that form is refused, and
//! the window each declared is checked here, on what the guard reads of it (`editor_under`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::Within;
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

/// The outside tests' document: one table (title, status, notes) with three records.
fn doc() -> TableDocument {
    let mut doc = TableDocument::create("Work.ktable", 0, 0).unwrap();
    for title in ["One", "Two", "Three"] {
        doc.execute("record.add", json!({"tableId":1,"values":{"title":title,"notes":"N"}})).unwrap();
    }
    doc
}

fn first(doc: &TableDocument, ty: &str) -> String {
    doc.file().kdm_state().objects_of_type(ty)[0].as_str().to_owned()
}

fn field_id(doc: &TableDocument, name: &str) -> String {
    let kdm_state = doc.file().kdm_state();
    kdm_state.objects_of_type("Field").into_iter().find(|id| kdm_state.get(id, "name").unwrap() == name).unwrap().as_str().to_owned()
}

fn windows(doc: &TableDocument, command: &str, params: &Value) -> Vec<Within> {
    doc.editor_under(command, params).unwrap_or_else(|e| panic!("{command}: {e}")).map(|under| under.within).unwrap_or_default()
}

fn holds(windows: &[Within], parent: &str, list: &str, at: usize) -> bool {
    windows.iter().any(|window| window.parent == json!(parent) && window.field == list && window.from == at && window.to == at + 1)
}

fn holds_any(windows: &[Within], list: &str) -> bool {
    windows.iter().any(|window| window.field == list)
}

#[test]
fn a_record_integer_holds_its_place_and_a_row_key_holds_none() {
    // was outside `id_windows::local_integer_addresses_hold_their_list_windows` and
    // `prefix_windows::list_preimages_on_same_server_local_addresses`: a record inserted above the
    // second record moves what `recordId: 2` names (relocated); one below does not.
    let doc = doc();
    let table = first(&doc, "Table");
    for (local, at) in [(1, 0), (2, 1)] {
        let by_integer = windows(&doc, "record.set", &json!({"tableId":1,"recordId":local,"values":{"title":"Mine"}}));
        assert!(holds(&by_integer, &table, "records", at), "recordId {local}: {by_integer:?}");
    }
    let row_key = doc.file().get_record(1, 2).unwrap().row_key;
    let by_key = windows(&doc, "record.set", &json!({"tableId":table,"recordId":row_key,"values":{"title":"Mine"}}));
    assert!(!holds_any(&by_key, "records"), "{by_key:?}");
}

#[test]
fn a_link_value_by_integer_holds_its_records_place() {
    // was outside `handler_dependencies::numeric_link_targets_hold_their_local_window`.
    let mut doc = doc();
    doc.execute("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}})).unwrap();
    let table = first(&doc, "Table");
    let record = doc.file().get_record(1, 1).unwrap().row_key;
    let by_integer = windows(&doc, "record.set", &json!({"tableId":table,"recordId":record,"values":{"friends":[2]}}));
    assert!(holds(&by_integer, &table, "records", 1), "{by_integer:?}");
    let target = doc.file().get_record(1, 2).unwrap().row_key;
    let by_key = windows(&doc, "record.set", &json!({"tableId":table,"recordId":record,"values":{"friends":[target]}}));
    assert!(!holds_any(&by_key, "records"), "{by_key:?}");
}

#[test]
fn a_widget_field_by_integer_holds_its_place_and_by_id_holds_none() {
    // was outside `id_windows::nested_uuid_addresses_do_not_hold_numeric_windows`: a field added
    // before the third moves what `fieldId: 3` inside a widget's config names.
    let doc = doc();
    let table = first(&doc, "Table");
    let widget = |field: Value| json!({"dashboardId":"review","title":"Review","sourceTable":table,"widgets":[{"id":"w","kind":"metric","config":{"tableId":table,"fieldId":field}}]});
    let by_integer = windows(&doc, "dashboard.set", &widget(json!(3)));
    assert!(holds(&by_integer, &table, "fields", 2), "{by_integer:?}");
    let by_id = windows(&doc, "dashboard.set", &widget(json!(field_id(&doc, "notes"))));
    assert!(!holds_any(&by_id, "fields"), "{by_id:?}");
}

#[test]
fn field_integers_and_field_destinations_hold_their_places() {
    // was outside `prefix_windows::all_command_windows_and_move_destinations_refuse_outside_prefix_removal`:
    // a field removed from before the place (deleted, or moved to another table) refuses each form.
    let mut doc = doc();
    doc.execute("field.add", json!({"tableId":1,"name":"four","title":"Four"})).unwrap();
    doc.execute("field.add", json!({"tableId":1,"name":"five","title":"Five"})).unwrap();
    let table = first(&doc, "Table");
    let five = field_id(&doc, "five");
    // field.set by its integer: the fourth field's place.
    let set = windows(&doc, "field.set", &json!({"tableId":table,"fieldId":4,"title":"Mine"}));
    assert!(holds(&set, &table, "fields", 3), "{set:?}");
    // fields.move by its integer: the fifth field's place.
    let moved = windows(&doc, "edit.transact", &json!({"ops":[{"op":"fields.move","tableId":table,"fieldIds":[5],"toIndex":3}]}));
    assert!(holds(&moved, &table, "fields", 4), "{moved:?}");
    // A destination by index (field.add's `order`, fields.move's `toIndex`), even for a field by id.
    for (command, params) in [
        ("field.add", json!({"tableId":table,"name":"mine","order":4})),
        ("edit.transact", json!({"ops":[{"op":"fields.move","tableId":table,"fieldIds":[five],"toIndex":3}]})),
    ] {
        let under = doc.editor_under(command, &params).unwrap().unwrap();
        let destination = under.within.iter().any(|window| window.parent == json!(table) && window.field == "fields");
        assert!(destination || !under.orders.is_empty(), "{command}: the destination is held: {under:?}");
    }
}

#[test]
fn a_link_target_table_by_integer_holds_its_place_among_the_tables() {
    // was outside `inline_seeds::inline_link_seed_holds_target_schema_and_local_address_window`:
    // reordering the tables moves what `targetTable: 1` names.
    let mut doc = doc();
    doc.execute("table.add", json!({"title":"Second"})).unwrap();
    let base = first(&doc, "Base");
    let table = first(&doc, "Table");
    let seed = |target: Value| json!({"title":"Linked","fields":[{"name":"friends","kind":"linkToRecord","options":{"targetTable":target}}]});
    let by_integer = windows(&doc, "table.add", &seed(json!(1)));
    assert!(holds(&by_integer, &base, "tables", 0), "{by_integer:?}");
    let by_id = windows(&doc, "table.add", &seed(json!(table)));
    assert!(!holds(&by_id, &base, "tables", 0), "{by_id:?}");
}

#[test]
fn a_field_integer_in_a_cell_write_holds_its_place() {
    // was the "field integer" row of outside `write_addresses::address_matrix`: inserting a field
    // above the third, or reordering the fields, moves what `fieldId: 3` names.
    let doc = doc();
    let table = first(&doc, "Table");
    let by_integer = windows(&doc, "field.set", &json!({"tableId":table,"fieldId":3,"title":"Mine"}));
    assert!(holds(&by_integer, &table, "fields", 2), "{by_integer:?}");
    let by_id = windows(&doc, "field.set", &json!({"tableId":table,"fieldId":field_id(&doc, "notes"),"title":"Mine"}));
    assert!(!holds_any(&by_id, "fields"), "{by_id:?}");
}
