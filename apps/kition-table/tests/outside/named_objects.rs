//! Every place a kept command names another object by id, as its target or inside a value (a
//! field's options, a view's sorts, groups, columns and filter, a record's values and links, a
//! dashboard's widgets, a new record's or field's neighbour): when another writer deleted that
//! object since the agent's basis, the agent's call is refused by the guard as `deleted`, naming
//! it, and the file is unchanged; never run to fail in the kit with "no such id".
use super::*;

/// The deletions another writer makes (the editor's integers: table 1's field 3 `notes`, table 2,
/// table 1's record 2).
const NOTES: (&str, &str) = ("field.delete", r#"{"tableId":1,"fieldId":3}"#);
const OTHER: (&str, &str) = ("table.delete", r#"{"tableId":2}"#);
const TWO: (&str, &str) = ("record.delete", r#"{"tableId":1,"recordId":2}"#);

#[tokio::test]
async fn an_object_named_anywhere_in_a_write_and_deleted_since_is_refused_as_deleted() {
    // (what, the deletion, the agent's step from the typed ids)
    type Step = fn(&Ids) -> (&'static str, Value);
    let rows: Vec<(&str, (&str, &str), Step)> = vec![
        ("table.set primaryField", NOTES, |i| ("table.set", json!({"id": i.table, "primaryField": i.notes}))),
        ("field.add before", NOTES, |i| ("field.add", json!({"table": i.table, "title": "New", "before": i.notes}))),
        ("field.add options.targetTable", OTHER, |i| {
            ("field.add", json!({"table": i.table, "title": "Link", "kind": "linkToRecord", "options": {"targetTable": i.other}}))
        }),
        ("field.add options.targetField", NOTES, |i| {
            ("field.add", json!({"table": i.table, "title": "Look", "kind": "lookup", "options": {"linkField": i.friends, "targetField": i.notes}}))
        }),
        ("field.add options.aiConfig.sourceField", NOTES, |i| {
            (
                "field.add",
                json!({"table": i.table, "title": "Sum", "kind": "ai", "options": {"aiConfig": {"kind": "summarize", "sourceField": i.notes}}}),
            )
        }),
        ("field.set options.targetField", NOTES, |i| {
            ("field.set", json!({"id": i.look, "options": {"linkField": i.friends, "targetField": i.notes}}))
        }),
        ("field.move before", NOTES, |i| ("field.move", json!({"ids": [i.status], "before": i.notes}))),
        ("field.move ids", NOTES, |i| ("field.move", json!({"ids": [i.notes]}))),
        ("table.add fields[].options.targetTable", OTHER, |i| {
            (
                "table.add",
                json!({"title": "New", "fields": [{"title": "Name"}, {"title": "Link", "kind": "linkToRecord", "options": {"targetTable": i.other}}]}),
            )
        }),
        ("tableView.add sorts", NOTES, |i| {
            ("tableView.add", json!({"table": i.table, "title": "S", "sorts": [{"field": i.notes, "direction": "ascending"}]}))
        }),
        ("tableView.add groups", NOTES, |i| {
            ("tableView.add", json!({"table": i.table, "title": "G", "groups": [{"field": i.notes, "direction": "descending"}]}))
        }),
        ("tableView.add columns", NOTES, |i| {
            ("tableView.add", json!({"table": i.table, "title": "C", "columns": [{"field": i.notes, "hidden": true}]}))
        }),
        ("tableView.add filter", NOTES, |i| {
            (
                "tableView.add",
                json!({"table": i.table, "title": "F", "filter": {"kind": "group", "conjunction": "and", "children": [{"kind": "condition", "field": i.notes, "operator": "isNotEmpty"}]}}),
            )
        }),
        ("tableView.set sorts", NOTES, |i| ("tableView.set", json!({"id": i.view, "sorts": [{"field": i.notes, "direction": "ascending"}]}))),
        ("tableView.set columns", NOTES, |i| ("tableView.set", json!({"id": i.view, "columns": [{"field": i.notes, "width": 200}]}))),
        ("tableView.set filter", NOTES, |i| {
            (
                "tableView.set",
                json!({"id": i.view, "filter": {"kind": "group", "conjunction": "or", "children": [{"kind": "group", "conjunction": "and", "children": [{"kind": "condition", "field": i.notes, "operator": "isEmpty"}]}]}}),
            )
        }),
        ("record.add values key", NOTES, |i| ("record.add", json!({"table": i.table, "records": [{"values": {i.notes.as_str().unwrap(): "x"}}]}))),
        ("record.add link value", TWO, |i| {
            ("record.add", json!({"table": i.table, "records": [{"values": {i.friends.as_str().unwrap(): [i.two]}}]}))
        }),
        ("record.add before", TWO, |i| ("record.add", json!({"table": i.table, "records": [{"values": {}}], "before": i.two}))),
        ("record.set id", TWO, |i| ("record.set", json!({"records": [{"id": i.two, "values": {}}]}))),
        ("record.set values key", NOTES, |i| ("record.set", json!({"records": [{"id": i.one, "values": {i.notes.as_str().unwrap(): "x"}}]}))),
        ("record.set link value", TWO, |i| ("record.set", json!({"records": [{"id": i.one, "values": {i.friends.as_str().unwrap(): [i.two]}}]}))),
        ("record.delete ids", TWO, |i| ("record.delete", json!({"ids": [i.two]}))),
        ("record.move before", TWO, |i| ("record.move", json!({"ids": [i.one], "before": i.two}))),
        ("record.duplicate before", TWO, |i| ("record.duplicate", json!({"ids": [i.one], "before": i.two}))),
        ("dashboard.add sourceTable", OTHER, |i| ("dashboard.add", json!({"title": "D", "sourceTable": i.other}))),
        ("dashboard.add widget field", NOTES, |i| {
            (
                "dashboard.add",
                json!({"title": "D", "sourceTable": i.table, "widgets": [{"id": "widget:w", "title": "W", "kind": "bar", "query": {"aggregation": "count", "groupByField": i.notes}}]}),
            )
        }),
        ("dashboard.add widget filter", NOTES, |i| {
            (
                "dashboard.add",
                json!({"title": "D", "sourceTable": i.table, "widgets": [{"id": "widget:w", "title": "W", "kind": "metric", "query": {"aggregation": "count", "filters": [{"field": i.notes, "operator": "isNotEmpty"}]}}]}),
            )
        }),
        ("dashboard.add widget columns", NOTES, |i| {
            (
                "dashboard.add",
                json!({"title": "D", "sourceTable": i.table, "widgets": [{"id": "widget:w", "title": "W", "kind": "table", "query": {"aggregation": "count", "columns": [i.notes]}}]}),
            )
        }),
        ("file.import table", OTHER, |i| ("file.import", json!({"path": "in.csv", "table": i.other}))),
        ("attachment.add table", OTHER, |i| ("attachment.add", json!({"table": i.other, "name": "a.txt", "mimeType": "text/plain", "data": "QQ=="}))),
    ];
    let mut mismatches = Vec::new();
    for (what, (command, params), step) in rows {
        let f = Fixture::new(Guard::Premise);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
        f.colleague("field.add", json!({"tableId":1,"name":"look","kind":"lookup","options":{"linkField":4,"targetField":1}}));
        f.colleague("table.add", json!({"title":"Other"}));
        std::fs::write(f.dir.path().join("in.csv"), "Title\nA\n").unwrap();
        let ids = Ids::read(&f);
        let basis = f.basis().await;
        f.colleague(command, serde_json::from_str(params).unwrap());
        let before = f.bytes();
        let (agent_command, agent_params) = step(&ids);
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":agent_command,"params":agent_params}],"check":false})).await;
        let deleted = answer
            .as_ref()
            .err()
            .filter(|error| error["error"]["code"] == "conflict")
            .and_then(|error| error["conflicts"].as_array().unwrap().iter().find(|conflict| conflict["reason"] == "deleted").cloned());
        if deleted.is_none() {
            mismatches.push(format!("{what}: {answer:?}"));
        } else if before != f.bytes() {
            mismatches.push(format!("{what}: refused, but the file changed"));
        }
        f.kits.shutdown().await;
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// The typed ids of the fixture's objects, as the agent read them at its basis.
struct Ids {
    table: Value,
    other: Value,
    view: Value,
    status: Value,
    notes: Value,
    friends: Value,
    look: Value,
    one: Value,
    two: Value,
}

impl Ids {
    fn read(f: &Fixture) -> Self {
        let inspect = f.disk().inspect().unwrap();
        let table = &inspect["tables"][0];
        let field = |name: &str| table["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["id"].clone();
        let records = table["records"]["records"].as_array().unwrap();
        Self {
            table: table["id"].clone(),
            other: inspect["tables"][1]["id"].clone(),
            view: table["views"][0]["id"].clone(),
            status: field("status"),
            notes: field("notes"),
            friends: field("friends"),
            look: field("look"),
            one: records[0]["id"].clone(),
            two: records[1]["id"].clone(),
        }
    }
}
