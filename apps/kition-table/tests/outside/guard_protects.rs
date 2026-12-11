//! The guard still protects (`kition-plan/standards/agent-interface.md`, section 4): every premise
//! the kit answers names an object by the id the guard reads others' changes by (the object's
//! own id; its tool id, `table:…`, once the schema declares one, [`guard_id`]).
//! For each kept write command (one per handler), through the agent's tools with `basis`: another
//! writer changes what the write reads of an object → refused as a conflict naming that object by
//! its typed id, the file unchanged; another writer changes something unrelated → the write
//! applies and the file holds both changes.
use super::*;

/// The fixture's objects by their typed ids, as the agent read them at its basis.
struct Ids {
    table: String,
    other: String,
    view: String,
    other_view: String,
    title: String,
    status: String,
    notes: String,
    one: String,
    two: String,
    three: String,
    board: String,
}

impl Ids {
    fn read(f: &Fixture) -> Self {
        let inspect = f.disk().inspect().unwrap();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let table = &inspect["tables"][0];
        let field = |name: &str| text(&table["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["id"]);
        let records = table["records"]["records"].as_array().unwrap();
        Self {
            table: text(&table["id"]),
            other: text(&inspect["tables"][1]["id"]),
            view: text(&table["views"][0]["id"]),
            other_view: text(&inspect["tables"][1]["views"][0]["id"]),
            title: field("title"),
            status: field("status"),
            notes: field("notes"),
            one: text(&records[0]["id"]),
            two: text(&records[1]["id"]),
            three: text(&records[2]["id"]),
            board: text(&inspect["dashboards"][0]["id"]),
        }
    }
}

/// The id the guard names an object by in a conflict: its typed id when the schema gives the
/// object's type a tool id (`toolId`), else the object's own id (the part after `table:`).
fn guard_id(typed: &str) -> String {
    let (word, id) = typed.split_once(':').unwrap();
    let ty = match word {
        "table" => "Table",
        "field" => "Field",
        "view" => "View",
        "record" => "Record",
        _ => "Dashboard",
    };
    let declared = kition_table_file::kdm::schema().type_def(ty).unwrap().tool_id.is_some();
    if declared { typed.to_owned() } else { id.to_owned() }
}

/// One kept write: the agent's step, another writer's change of what it reads (and the object
/// the refusal names), another writer's unrelated change, and what the file holds of both after
/// the write applied.
struct Row {
    what: &'static str,
    step: fn(&Ids) -> (&'static str, Value),
    related: (&'static str, &'static str),
    names: fn(&Ids) -> String,
    unrelated: (&'static str, &'static str),
    both: fn(&TableDocument) -> bool,
}

fn record_value(doc: &TableDocument, record: i64, field: &str) -> Value {
    doc.file().list_records(1).unwrap().into_iter().find(|row| row.id == record).map(|row| row.values[field].clone()).unwrap_or(Value::Null)
}

/// The unrelated change most rows take: another writer's title of the third record (found by its
/// title: a file opened again numbers its records afresh).
fn theirs_kept(doc: &TableDocument) -> bool {
    doc.file().list_records(1).unwrap().iter().any(|row| row.values["title"] == "Theirs")
}

fn rows() -> Vec<Row> {
    let unrelated_cell = ("record.set", r#"{"tableId":1,"recordId":3,"values":{"title":"Theirs"}}"#);
    vec![
        Row {
            what: "table.set",
            step: |i| ("table.set", json!({"id": i.table, "title": "Mine"})),
            related: ("table.set", r#"{"tableId":1,"title":"Theirs"}"#),
            names: |i| i.table.clone(),
            unrelated: ("table.set", r#"{"tableId":2,"title":"Theirs"}"#),
            both: |doc| doc.file().get_table(1).unwrap().title == "Mine" && doc.file().get_table(2).unwrap().title == "Theirs",
        },
        Row {
            what: "table.add",
            step: |i| {
                (
                    "table.add",
                    json!({"title": "Linked", "fields": [{"title": "Title", "name": "title"}, {"title": "Other", "name": "other", "kind": "linkToRecord", "options": {"targetTable": i.other}}]}),
                )
            },
            related: ("table.delete", r#"{"tableId":2}"#),
            names: |i| i.other.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_tables().unwrap().len() == 3 && theirs_kept(doc),
        },
        Row {
            what: "table.delete",
            step: |i| ("table.delete", json!({"id": i.other})),
            related: ("table.set", r#"{"tableId":2,"title":"Theirs"}"#),
            names: |i| i.other.clone(),
            unrelated: ("table.set", r#"{"tableId":1,"title":"Theirs"}"#),
            both: |doc| doc.file().list_tables().unwrap().len() == 1 && doc.file().get_table(1).unwrap().title == "Theirs",
        },
        Row {
            what: "field.set",
            step: |i| ("field.set", json!({"id": i.notes, "title": "Mine"})),
            related: ("field.set", r#"{"tableId":1,"fieldId":3,"title":"Theirs"}"#),
            names: |i| i.notes.clone(),
            unrelated: ("field.set", r#"{"tableId":1,"fieldId":1,"title":"Theirs"}"#),
            both: |doc| doc.file().get_field(1, 3).unwrap().title == "Mine" && doc.file().get_field(1, 1).unwrap().title == "Theirs",
        },
        Row {
            what: "field.delete",
            step: |i| ("field.delete", json!({"id": i.status})),
            related: ("record.set", r#"{"tableId":1,"recordId":1,"values":{"status":"Done"}}"#),
            names: |i| i.one.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_fields(1).unwrap().len() == 2 && theirs_kept(doc),
        },
        Row {
            what: "field.duplicate",
            step: |i| ("field.duplicate", json!({"id": i.status})),
            related: ("field.set", r#"{"tableId":1,"fieldId":2,"title":"Theirs"}"#),
            names: |i| i.status.clone(),
            unrelated: ("field.set", r#"{"tableId":1,"fieldId":1,"title":"Theirs"}"#),
            both: |doc| doc.file().list_fields(1).unwrap().len() == 4 && doc.file().get_field(1, 1).unwrap().title == "Theirs",
        },
        Row {
            what: "field.add",
            step: |i| ("field.add", json!({"table": i.table, "title": "Extra", "before": i.notes})),
            related: ("field.delete", r#"{"tableId":1,"fieldId":3}"#),
            names: |i| i.notes.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_fields(1).unwrap().len() == 4 && theirs_kept(doc),
        },
        Row {
            what: "field.move",
            step: |i| ("field.move", json!({"ids": [i.notes], "before": i.status})),
            related: ("field.delete", r#"{"tableId":1,"fieldId":2}"#),
            names: |i| i.status.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_fields(1).unwrap()[1].name == "notes" && theirs_kept(doc),
        },
        Row {
            what: "tableView.set",
            step: |i| ("tableView.set", json!({"id": i.view, "title": "Mine"})),
            related: ("tableView.set", r#"{"tableId":1,"viewId":1,"title":"Theirs"}"#),
            names: |i| i.view.clone(),
            unrelated: ("table.set", r#"{"tableId":2,"title":"Theirs"}"#),
            both: |doc| doc.file().get_table(1).unwrap().views[0].title == "Mine" && doc.file().get_table(2).unwrap().title == "Theirs",
        },
        Row {
            what: "tableView.add",
            step: |i| ("tableView.add", json!({"table": i.table, "title": "Sorted", "sorts": [{"field": i.notes, "direction": "ascending"}]})),
            related: ("field.delete", r#"{"tableId":1,"fieldId":3}"#),
            names: |i| i.notes.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().get_table(1).unwrap().views.len() == 2 && theirs_kept(doc),
        },
        Row {
            what: "tableView.delete",
            step: |i| ("tableView.delete", json!({"id": i.other_view})),
            related: ("tableView.set", r#"{"tableId":2,"viewId":2,"title":"Theirs"}"#),
            names: |i| i.other_view.clone(),
            unrelated: ("tableView.set", r#"{"tableId":1,"viewId":1,"title":"Theirs"}"#),
            both: |doc| doc.file().get_table(2).unwrap().views.is_empty() && doc.file().get_table(1).unwrap().views[0].title == "Theirs",
        },
        Row {
            what: "record.set",
            step: |i| ("record.set", json!({"records": [{"id": i.one, "values": {i.title.as_str(): "Mine"}}]})),
            related: ("record.set", r#"{"tableId":1,"recordId":1,"values":{"title":"Theirs"}}"#),
            names: |i| i.one.clone(),
            unrelated: ("record.set", r#"{"tableId":1,"recordId":1,"values":{"status":"Done"}}"#),
            both: |doc| record_value(doc, 1, "title") == "Mine" && record_value(doc, 1, "status") == "Done",
        },
        Row {
            what: "record.add",
            step: |i| ("record.add", json!({"table": i.table, "records": [{"values": {i.title.as_str(): "Four"}}], "before": i.two})),
            related: ("record.delete", r#"{"tableId":1,"recordId":2}"#),
            names: |i| i.two.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_records(1).unwrap().len() == 4 && theirs_kept(doc),
        },
        Row {
            what: "record.delete",
            step: |i| ("record.delete", json!({"ids": [i.two]})),
            related: ("record.set", r#"{"tableId":1,"recordId":2,"values":{"title":"Theirs"}}"#),
            names: |i| i.two.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_records(1).unwrap().len() == 2 && theirs_kept(doc),
        },
        Row {
            what: "record.move",
            step: |i| ("record.move", json!({"ids": [i.three], "before": i.two})),
            related: ("record.delete", r#"{"tableId":1,"recordId":2}"#),
            names: |i| i.two.clone(),
            unrelated: ("record.set", r#"{"tableId":1,"recordId":1,"values":{"title":"Theirs"}}"#),
            both: |doc| {
                let titles: Vec<Value> = doc.file().list_records(1).unwrap().into_iter().map(|row| row.values["title"].clone()).collect();
                titles == [json!("Theirs"), json!("Three"), json!("Two")]
            },
        },
        Row {
            what: "record.duplicate",
            step: |i| ("record.duplicate", json!({"ids": [i.one]})),
            related: ("record.set", r#"{"tableId":1,"recordId":1,"values":{"title":"Theirs"}}"#),
            names: |i| i.one.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_records(1).unwrap().len() == 4 && theirs_kept(doc),
        },
        Row {
            what: "dashboard.set",
            step: |i| ("dashboard.set", json!({"id": i.board, "title": "Mine"})),
            related: ("dashboard.set", r#"{"dashboardId":"board","title":"Theirs"}"#),
            names: |i| i.board.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_dashboards().unwrap()[0].name == "Mine" && theirs_kept(doc),
        },
        Row {
            what: "dashboard.delete",
            step: |i| ("dashboard.delete", json!({"id": i.board})),
            related: ("dashboard.set", r#"{"dashboardId":"board","title":"Theirs"}"#),
            names: |i| i.board.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_dashboards().unwrap().is_empty() && theirs_kept(doc),
        },
        Row {
            what: "dashboard.add",
            step: |i| {
                (
                    "dashboard.add",
                    json!({"title": "Count", "sourceTable": i.other, "widgets": [{"id": "widget:n", "title": "N", "kind": "metric", "query": {"aggregation": "count"}}]}),
                )
            },
            related: ("table.delete", r#"{"tableId":2}"#),
            names: |i| i.other.clone(),
            unrelated: unrelated_cell,
            both: |doc| doc.file().list_dashboards().unwrap().len() == 2 && theirs_kept(doc),
        },
        Row {
            what: "file.import",
            step: |i| ("file.import", json!({"path": "in.csv", "table": i.table})),
            related: ("field.set", r#"{"tableId":1,"fieldId":3,"title":"Changed mapping"}"#),
            names: |i| i.notes.clone(),
            unrelated: ("record.set", r#"{"tableId":1,"recordId":2,"values":{"title":"Theirs"}}"#),
            both: |doc| doc.file().list_records(1).unwrap().len() == 4 && record_value(doc, 2, "title") == "Theirs",
        },
        Row {
            what: "attachment.add",
            step: |i| ("attachment.add", json!({"table": i.other, "name": "a.txt", "mimeType": "text/plain", "data": "QQ=="})),
            related: ("table.delete", r#"{"tableId":2}"#),
            names: |i| i.other.clone(),
            unrelated: unrelated_cell,
            both: theirs_kept,
        },
    ]
}

#[tokio::test]
async fn every_kept_write_is_refused_naming_the_typed_id_another_writer_changed_and_applies_beside_an_unrelated_change() {
    let mut mismatches = Vec::new();
    for row in rows() {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            f.colleague("table.add", json!({"title":"Other"}));
            f.colleague("dashboard.set", json!({"dashboardId":"board","title":"Board"}));
            std::fs::write(f.dir.path().join("in.csv"), "Title,Notes\nFour,Mine\n").unwrap();
            let ids = Ids::read(&f);
            let basis = f.basis().await;
            let (command, params) = if related { row.related } else { row.unrelated };
            f.colleague(command, serde_json::from_str(params).unwrap());
            let before = f.bytes();
            let (agent_command, agent_params) = (row.step)(&ids);
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":agent_command,"params":agent_params}],"check":false})).await;
            let label =
                format!("{} (another writer {}): {answer:?}", row.what, if related { "changed what it reads" } else { "changed something else" });
            if related {
                let named = guard_id(&(row.names)(&ids));
                let refused = answer.as_ref().err().filter(|error| error["error"]["code"] == "conflict");
                let names =
                    refused.is_some_and(|error| error["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["id"] == named.as_str()));
                if !names {
                    mismatches.push(format!("{label}: expected a conflict naming {named}"));
                } else if before != f.bytes() {
                    mismatches.push(format!("{label}: refused, but the file changed"));
                }
            } else if answer.is_err() {
                mismatches.push(format!("{label}: expected it to apply"));
            } else if !(row.both)(&f.disk()) {
                mismatches.push(format!("{label}: the file does not hold both changes"));
            }
            f.kits.shutdown().await;
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
