//! An explicit table or field `name` is kept as given, or refused: `table.add`
//! (`name`, `fields[i].name`) and `field.add` (`name`) answer `invalid_params` with one
//! `data.errors` entry per name the engine would have rewritten, one not in internal-name form or
//! already taken, and the call changes nothing. Names derived from titles are as before.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

/// An `invalid_params` refusal as a host answers it: its `detail` and `data.errors`.
struct Refusal {
    #[allow(dead_code)]
    detail: String,
    data: Value,
}

fn document(name: &str) -> (TableDocument, String, ()) {
    // The editor's own path (no host's gate): an agent writes the one way `table_run` offers,
    // values keyed by field id, and these names and keys are the editor's.
    let kit = TableDocument::create(&format!("{name}.ktable"), 0, 0).unwrap();
    let id = String::new();
    (kit, id, ())
}

fn run(kit: &mut TableDocument, _id: &str, command: &str, call: Value) -> Value {
    kit.execute(command, call).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// The `invalid_params` answer's `data.errors` as `(path, message)` pairs.
fn refused(kit: &mut TableDocument, _id: &str, command: &str, call: Value) -> Vec<(String, String)> {
    let message = match kit.execute(command, call) {
        Ok(answer) => panic!("{command} ran: {answer}"),
        Err(message) => message,
    };
    let (detail, errors) = kition_kit::schema::parse_refusal(&message).unwrap_or_else(|| panic!("{command}: not invalid params: {message}"));
    let error = Refusal {
        detail: detail.to_owned(),
        data: json!({ "errors": errors.iter().map(|error| serde_json::to_value(error).unwrap()).collect::<Vec<_>>() }),
    };
    let data = error.data;
    data["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("no data.errors: {data}"))
        .iter()
        .map(|entry| {
            assert!(entry["expected"].as_str().unwrap().contains("^[a-z](?:[a-z0-9_]*[a-z0-9])?$"), "{entry}");
            (entry["path"].as_str().unwrap().to_owned(), entry["message"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn table_count(kit: &mut TableDocument, id: &str) -> usize {
    let answer = run(kit, id, "table.list", json!({}));
    answer["result"]["items"].as_array().map(Vec::len).unwrap_or_else(|| panic!("table.list: {answer}"))
}

#[test]
fn tables_create_refuses_names_it_would_rewrite_and_writes_nothing() {
    let (mut kit, id, _folder) = document("create");
    let before = table_count(&mut kit, &id);
    // The issue's request: two explicit names the engine rewrote to `x` and `name_2`.
    let fields = json!([
        { "title": "Name", "name": "name", "kind": "text", "primary": true },
        { "title": "电话" },
        { "title": "Ünïcode Field-2" },
        { "title": "Phone", "name": "电话x" },
        { "title": "Dup", "name": "name" },
    ]);
    let errors = refused(&mut kit, &id, "table.add", json!({ "name": "c", "fields": fields }));
    assert_eq!(
        errors,
        [
            ("/fields/3/name".to_owned(), "`fields[3].name` \"电话x\" is not an internal name; as one it would be `x`".to_owned()),
            ("/fields/4/name".to_owned(), "`fields[4].name` \"name\" is taken by another field of this request".to_owned()),
        ]
    );
    assert_eq!(table_count(&mut kit, &id), before, "nothing was written");

    // An explicit name a derived one took first is refused too: the host names both.
    let clash = json!([{ "title": "Name" }, { "title": "Full name", "name": "name" }]);
    assert_eq!(refused(&mut kit, &id, "table.add", json!({ "title": "People", "fields": clash }))[0].0, "/fields/1/name");
    // The table's own name: in form, and not another table's.
    assert_eq!(refused(&mut kit, &id, "table.add", json!({ "name": "Contacts" }))[0].0, "/name");
    run(&mut kit, &id, "table.add", json!({ "title": "Contacts", "name": "contacts" }));
    assert_eq!(
        refused(&mut kit, &id, "table.add", json!({ "title": "Contacts", "name": "contacts" }))[0].1,
        "`name` \"contacts\" is taken by a table of this document"
    );

    // Explicit names in form are kept; names derived from titles are as before.
    let fields = json!([
        { "title": "Name", "name": "name", "kind": "text", "primary": true },
        { "title": "电话" },
        { "title": "Ünïcode Field-2" },
        { "title": "Phone", "name": "phone_number" },
        { "title": "Name" },
    ]);
    let table = run(&mut kit, &id, "table.add", json!({ "title": "People", "fields": fields }));
    let names: Vec<&str> = table["result"]["fields"].as_array().unwrap().iter().map(|field| field["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["name", "field", "n_code_field_2", "phone_number", "name_2"]);
}

#[test]
fn fields_create_refuses_a_name_in_use_or_out_of_form() {
    let (mut kit, id, _folder) = document("field");
    let table = run(&mut kit, &id, "table.add", json!({ "title": "Contacts", "fields": [{ "title": "Email", "name": "email", "primary": true }] }));
    let table_id = table["result"]["id"].clone();
    let fields = |kit: &mut TableDocument| {
        let answer = run(kit, &id, "field.list", json!({ "tableId": table_id }));
        answer["result"]["items"].as_array().or_else(|| answer["result"].as_array()).map(Vec::len).unwrap_or_else(|| panic!("field.list: {answer}"))
    };
    let before = fields(&mut kit);
    assert_eq!(
        refused(&mut kit, &id, "field.add", json!({ "tableId": table_id, "title": "Mail", "name": "email" })),
        [("/name".to_owned(), "`name` \"email\" is taken by a field of this table".to_owned())]
    );
    assert_eq!(refused(&mut kit, &id, "field.add", json!({ "tableId": table_id, "title": "Phone", "name": "Phone" }))[0].0, "/name");
    assert_eq!(fields(&mut kit), before, "nothing was written");
    let created = run(&mut kit, &id, "field.add", json!({ "tableId": table_id, "title": "Phone", "name": "phone" }));
    assert_eq!(created["result"]["name"], "phone");
}
