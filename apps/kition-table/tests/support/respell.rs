//! An editor-path call (`tableId`, `recordId`, field names, row keys …) spelled the one way an
//! agent writes it (one way per thing, decision P1 of 2026-12-11): the same change, through the
//! commands `table_run` offers an agent, with typed ids and values keyed by field id. The tests
//! that reach the kit as an agent build their calls with the editor's ids, as the document a
//! colleague edits has them, and send them through this.
#![allow(dead_code)]

use kition_table_file::ObjectKind;
use kition_table_kit::TableDocument;
use serde_json::{Map, Value, json};

fn typed(doc: &TableDocument, kind: ObjectKind, word: &str, local: &Value) -> Value {
    let id = match local {
        Value::Number(number) => number.as_i64().and_then(|local| doc.file().tool_id(kind, local)),
        Value::String(text) if text.parse::<i64>().is_ok() => doc.file().tool_id(kind, text.parse().unwrap()),
        Value::String(text) if text.contains(':') => return local.clone(),
        Value::String(text) => Some(text.clone()),
        _ => None,
    };
    id.map_or(Value::Null, |id| json!(format!("{word}:{id}")))
}

pub fn table(doc: &TableDocument, local: &Value) -> Value {
    typed(doc, ObjectKind::Table, "table", local)
}

pub fn field(doc: &TableDocument, local: &Value) -> Value {
    typed(doc, ObjectKind::Field, "field", local)
}

pub fn view(doc: &TableDocument, local: &Value) -> Value {
    typed(doc, ObjectKind::View, "view", local)
}

/// A record by its editor integer or its row key.
pub fn record(doc: &TableDocument, local: &Value) -> Value {
    match local {
        Value::Object(map) => record(doc, map.get("rowKey").unwrap_or(&Value::Null)),
        other => typed(doc, ObjectKind::Record, "record", other),
    }
}

fn fields(doc: &TableDocument, table: i64) -> Vec<kition_table_file::Field> {
    doc.file().list_fields(table).unwrap_or_default()
}

/// A field of `table` by its name, its title or its integer.
fn field_named(doc: &TableDocument, table: i64, key: &str) -> Value {
    let found = fields(doc, table).into_iter().find(|field| field.name == key || field.id.to_string() == key);
    found.map_or_else(|| json!(format!("field:{key}")), |field| field_typed(doc, &field))
}

fn field_typed(doc: &TableDocument, field: &kition_table_file::Field) -> Value {
    field_of(doc, field.id)
}

fn field_of(doc: &TableDocument, local: i64) -> Value {
    field(doc, &json!(local))
}

/// Values keyed by field name, as the editor writes them, keyed by field id; a link's records by id.
pub fn values(doc: &TableDocument, table: i64, values: &Value) -> Value {
    let all = fields(doc, table);
    let mut out = Map::new();
    for (key, value) in values.as_object().into_iter().flatten() {
        let found = all.iter().find(|field| field.name == *key || field.id.to_string() == *key);
        let id = found.and_then(|field| field_typed(doc, field).as_str().map(str::to_owned)).unwrap_or_else(|| format!("field:{key}"));
        let value = match found {
            Some(field) if field.field_type == "linkToRecord" && !value.is_null() => {
                let items: Vec<Value> = match value {
                    Value::Array(items) => items.clone(),
                    other => vec![other.clone()],
                };
                Value::Array(items.iter().map(|item| record(doc, item)).collect())
            }
            _ => value.clone(),
        };
        out.insert(id, value);
    }
    Value::Object(out)
}

/// Field options as the editor writes them, as an agent writes them.
pub fn options(doc: &TableDocument, options: &Value) -> Value {
    let Some(map) = options.as_object() else { return options.clone() };
    let tones = map.get("choiceTones").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut out = Map::new();
    for (key, value) in map {
        let value = match key.as_str() {
            "choiceTones" => continue,
            "choices" => Value::Array(
                value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|choice| match choice {
                        Value::String(name) => {
                            let mut entry = json!({ "name": name });
                            if let Some(color) = tones.get(name).filter(|color| !color.is_null()) {
                                entry["color"] = color.clone();
                            }
                            entry
                        }
                        other => other.clone(),
                    })
                    .collect(),
            ),
            "targetTable" => table(doc, value),
            "symmetricField" | "linkField" | "targetField" => field(doc, value),
            "aiConfig" => {
                let mut config = value.as_object().cloned().unwrap_or_default();
                if let Some(source) = config.remove("sourceField") {
                    config.insert("sourceField".into(), field(doc, &source));
                }
                if let Some(name) = config.remove("sourceFieldName") {
                    let owner = doc
                        .file()
                        .list_tables()
                        .unwrap_or_default()
                        .into_iter()
                        .find(|table| table.fields.iter().any(|field| json!(field.name) == name));
                    if let Some(owner) = owner {
                        config.insert("sourceField".into(), field_named(doc, owner.id, name.as_str().unwrap_or_default()));
                    }
                }
                Value::Object(config)
            }
            _ => value.clone(),
        };
        out.insert(key.clone(), value);
    }
    Value::Object(out)
}

fn field_body(doc: &TableDocument, params: &Value, out: &mut Map<String, Value>) {
    for key in ["title", "name", "kind", "required", "readonly", "formula"] {
        if let Some(value) = params.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(value) = params.get("options").filter(|value| !value.is_null()) {
        out.insert("options".into(), options(doc, value));
    }
    if let Some(prompt) = params.get("aiPrompt").and_then(Value::as_str) {
        let mut options = out.get("options").cloned().unwrap_or_else(|| json!({}));
        options["aiConfig"]["prompt"] = json!(prompt);
        out.insert("options".into(), options);
    }
}

fn int(value: &Value) -> i64 {
    value.as_i64().or_else(|| value.as_str()?.parse().ok()).unwrap_or_default()
}

/// The editor's integer a call names: an integer, its digits, a typed id or a bare id.
fn local(doc: &TableDocument, value: &Value) -> i64 {
    if let Some(local) = value.as_i64().or_else(|| value.as_str()?.parse().ok()) {
        return local;
    }
    let text = value.as_str().unwrap_or_default();
    let bare = text.split_once(':').map_or(text, |(_, id)| id);
    [ObjectKind::Table, ObjectKind::Field, ObjectKind::View, ObjectKind::Record]
        .into_iter()
        .find_map(|kind| doc.file().local_id(kind, bare))
        .unwrap_or_default()
}

/// The record at place `position` (from 1) of `table`.
fn record_at(doc: &TableDocument, table: i64, position: i64) -> Option<Value> {
    let records = doc.file().list_records(table).ok()?;
    records.iter().find(|record| record.order >= position).map(|record| json!(format!("record:{}", record.row_key)))
}

fn tree(doc: &TableDocument, table: i64, tree: &Value) -> Value {
    let children: Vec<Value> = tree["children"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|child| match (child.get("group"), child.get("condition")) {
            (Some(group), _) => self::tree(doc, table, group),
            (_, Some(condition)) => {
                let mut entry = json!({ "kind": "condition", "field": field(doc, &condition["fieldId"]), "operator": condition["operator"] });
                if !condition["value"].is_null() {
                    entry["value"] = condition["value"].clone();
                }
                let _ = table;
                entry
            }
            _ => json!(null),
        })
        .collect();
    json!({ "kind": "group", "conjunction": tree["conjunction"].as_str().filter(|word| !word.is_empty()).unwrap_or("and"), "children": children })
}

fn sorts(doc: &TableDocument, items: &Value) -> Value {
    Value::Array(
        items
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let direction = item["direction"].as_str().unwrap_or("ascending");
                json!({ "field": field(doc, &item["fieldId"]), "direction": direction })
            })
            .collect(),
    )
}

/// A view's column as it is now, with `hidden` or `width` changed.
fn column(doc: &TableDocument, view: i64, field_id: i64, params: &Value) -> Value {
    let layout = doc.file().list_view_fields(view).unwrap_or_default().into_iter().find(|layout| layout.field_id == field_id);
    let hidden = params.get("hidden").and_then(Value::as_bool).unwrap_or_else(|| layout.as_ref().is_some_and(|layout| !layout.visible));
    let width = params.get("width").and_then(Value::as_i64).or_else(|| layout.as_ref().map(|layout| layout.width));
    let mut entry = json!({ "field": field_of(doc, field_id) });
    if hidden {
        entry["hidden"] = json!(true);
    }
    if let Some(width) = width.filter(|width| *width != kition_table_file::DEFAULT_COLUMN_WIDTH) {
        entry["width"] = json!(width.clamp(40, 1200));
    }
    entry
}

/// The steps an agent runs for the editor's call `command` with `params`, on `doc` as it is.
pub fn steps(doc: &TableDocument, command: &str, params: &Value) -> Vec<Value> {
    let step = |command: &str, params: Value| json!({ "command": command, "params": params });
    let table_id = local(doc, &params["tableId"]);
    match command {
        "history.undo" => vec![step("edit.undo", json!({}))],
        "history.redo" => vec![step("edit.redo", json!({}))],
        "table.add" => {
            let mut out = Map::new();
            for key in ["title", "name", "description", "views"] {
                if let Some(value) = params.get(key) {
                    out.insert(key.into(), value.clone());
                }
            }
            if let Some(list) = params["fields"].as_array() {
                // The primary field goes first: the one way to name it when the table is made.
                let mut ordered: Vec<&Value> = list.iter().filter(|field| field["primary"] == true).collect();
                ordered.extend(list.iter().filter(|field| field["primary"] != true));
                let fields: Vec<Value> = ordered
                    .into_iter()
                    .map(|item| {
                        let mut body = Map::new();
                        field_body(doc, item, &mut body);
                        Value::Object(body)
                    })
                    .collect();
                out.insert("fields".into(), Value::Array(fields));
            }
            vec![step("table.add", Value::Object(out))]
        }
        "table.set" => {
            let mut out = json!({ "id": table(doc, &params["tableId"]) });
            for key in ["title", "description"] {
                if let Some(value) = params.get(key) {
                    out[key] = value.clone();
                }
            }
            if let Some(primary) = params.get("primaryField") {
                out["primaryField"] = field(doc, primary);
            }
            vec![step("table.set", out)]
        }
        "table.delete" => vec![step("table.delete", json!({ "id": table(doc, &params["tableId"]) }))],
        "field.add" => {
            let mut out = Map::new();
            out.insert("table".into(), table(doc, &params["tableId"]));
            field_body(doc, params, &mut out);
            if let Some(order) = params.get("order").and_then(Value::as_i64) {
                let listed = fields(doc, table_id);
                if let Some(before) = listed.get(usize::try_from(order.max(1) - 1).unwrap_or(usize::MAX)) {
                    out.insert("before".into(), field_typed(doc, before));
                }
            }
            vec![step("field.add", Value::Object(out))]
        }
        "field.set" => {
            let mut out = Map::new();
            out.insert("id".into(), field(doc, &params["fieldId"]));
            field_body(doc, params, &mut out);
            let mut steps = vec![step("field.set", Value::Object(out))];
            if params["isPrimary"] == true {
                steps.push(step("table.set", json!({ "id": table(doc, &params["tableId"]), "primaryField": field(doc, &params["fieldId"]) })));
            }
            steps
        }
        "field.delete" | "field.duplicate" => vec![step(command, json!({ "id": field(doc, &params["fieldId"]) }))],
        "tableView.add" => {
            let mut out = json!({ "table": table(doc, &params["tableId"]), "title": params["title"] });
            if let Some(kind) = params.get("kind") {
                out["kind"] = kind.clone();
            }
            view_config(doc, table_id, params, &mut out);
            vec![step("tableView.add", out)]
        }
        "tableView.set" => {
            let mut out = json!({ "id": view(doc, &params["viewId"]) });
            for key in ["title", "kind"] {
                if let Some(value) = params.get(key) {
                    out[key] = value.clone();
                }
            }
            view_config(doc, table_id, params, &mut out);
            vec![step("tableView.set", out)]
        }
        "tableView.delete" => vec![step("tableView.delete", json!({ "id": view(doc, &params["viewId"]) }))],
        "tableView.setFilterTree" => {
            let filter = if params["tree"].is_object() { tree(doc, table_id, &params["tree"]) } else { json!({ "kind": "group", "conjunction": "and", "children": [] }) };
            vec![step("tableView.set", json!({ "id": view(doc, &params["viewId"]), "filter": filter }))]
        }
        "tableView.setSorts" | "tableView.setGroups" => {
            let key = if command == "tableView.setSorts" { "sorts" } else { "groups" };
            vec![step("tableView.set", json!({ "id": view(doc, &params["viewId"]), key: sorts(doc, &params["items"]) }))]
        }
        "tableView.setConfig" => {
            let mut out = json!({ "id": view(doc, &params["viewId"]) });
            for key in ["rowHeight", "frozenColumnCount"] {
                if let Some(value) = params.get(key) {
                    out[key] = value.clone();
                }
            }
            vec![step("tableView.set", out)]
        }
        "tableView.setField" => {
            let view_id = local(doc, &params["viewId"]);
            vec![step("tableView.set", json!({ "id": view(doc, &params["viewId"]), "columns": [column(doc, view_id, local(doc, &params["fieldId"]), params)] }))]
        }
        "record.add" => {
            let mut out = json!({ "table": table(doc, &params["tableId"]), "records": [{ "values": values(doc, table_id, &params["values"]) }] });
            if let Some(before) = params.get("order").and_then(Value::as_i64).and_then(|order| record_at(doc, table_id, order)) {
                out["before"] = before;
            }
            vec![step("record.add", out)]
        }
        "record.set" => {
            let id = record(doc, &params["recordId"]);
            let mut steps = Vec::new();
            if params.get("values").is_some() {
                steps.push(step("record.set", json!({ "records": [{ "id": id, "values": values(doc, table_id, &params["values"]) }] })));
            }
            if let Some(order) = params.get("order").and_then(Value::as_i64) {
                let mut moved = json!({ "ids": [id] });
                if let Some(before) = record_at(doc, table_id, order).filter(|before| *before != id) {
                    moved["before"] = before;
                }
                steps.push(step("record.move", moved));
            }
            steps
        }
        "record.delete" => vec![step("record.delete", json!({ "ids": [record(doc, &params["recordId"])] }))],
        "record.bulkDelete" => vec![step("record.delete", json!({ "ids": params["rowKeys"].as_array().into_iter().flatten().map(|key| record(doc, key)).collect::<Vec<_>>() }))],
        "record.bulkCopy" => {
            let mut out = json!({ "ids": params["rowKeys"].as_array().into_iter().flatten().map(|key| record(doc, key)).collect::<Vec<_>>() });
            if let Some(before) = params.get("targetPosition").and_then(Value::as_i64).filter(|position| *position > 0).and_then(|position| record_at(doc, table_id, position)) {
                out["before"] = before;
            }
            vec![step("record.duplicate", out)]
        }
        "recordLink.replace" => {
            let field_name = field(doc, &params["fieldId"]);
            let linked: Vec<Value> = params["targetRowKeys"].as_array().into_iter().flatten().map(|key| record(doc, key)).collect();
            vec![step("record.set", json!({ "records": [{ "id": record(doc, &params["recordId"]), "values": { field_name.as_str().unwrap(): linked } }] }))]
        }
        "edit.transact" => params["ops"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|op| {
                let table_id = local(doc, &op["tableId"]);
                match op["op"].as_str() {
                    Some("cells.set") => vec![step(
                        "record.set",
                        json!({ "records": op["records"].as_array().into_iter().flatten().map(|row| json!({ "id": record(doc, &row["rowKey"]), "values": values(doc, table_id, &row["values"]) })).collect::<Vec<_>>() }),
                    )],
                    Some("records.create") => {
                        let mut out = json!({ "table": table(doc, &op["tableId"]), "records": op["records"].as_array().into_iter().flatten().map(|row| json!({ "values": values(doc, table_id, row) })).collect::<Vec<_>>() });
                        if let Some(before) = op["at"].get("before").filter(|before| !before.is_null()) {
                            out["before"] = record(doc, before);
                        }
                        vec![step("record.add", out)]
                    }
                    Some("records.delete") => vec![step("record.delete", json!({ "ids": op["rowKeys"].as_array().into_iter().flatten().map(|key| record(doc, key)).collect::<Vec<_>>() }))],
                    Some("records.move") => {
                        let mut out = json!({ "ids": op["rowKeys"].as_array().into_iter().flatten().map(|key| record(doc, key)).collect::<Vec<_>>() });
                        if !op["before"].is_null() {
                            out["before"] = record(doc, &op["before"]);
                        }
                        vec![step("record.move", out)]
                    }
                    Some("fields.move") => {
                        let moving: Vec<i64> = op["fieldIds"].as_array().into_iter().flatten().map(|id| local(doc, id)).collect();
                        let rest: Vec<i64> = fields(doc, table_id).into_iter().map(|field| field.id).filter(|id| !moving.contains(id)).collect();
                        let mut out = json!({ "ids": moving.iter().map(|id| field_of(doc, *id)).collect::<Vec<_>>() });
                        if let Some(before) = op["toIndex"].as_u64().and_then(|index| rest.get(usize::try_from(index).unwrap_or(usize::MAX))) {
                            out["before"] = field_of(doc, *before);
                        }
                        vec![step("field.move", out)]
                    }
                    _ => vec![step("edit.transact", json!({ "ops": [op] }))],
                }
            })
            .collect(),
        "dashboard.set" => {
            let key = params["dashboardId"].as_str().unwrap_or_default().to_owned();
            let exists = doc.file().list_dashboards().unwrap_or_default().iter().any(|dashboard| dashboard.id == key);
            let source = params.get("sourceTable").map(|table| local(doc, table)).filter(|table| *table > 0);
            let field = |name: &Value| -> Value {
                let found = source.and_then(|table| fields(doc, table).into_iter().find(|field| json!(field.name) == *name));
                found.map_or(Value::Null, |field| field_typed(doc, &field))
            };
            let widgets: Vec<Value> = params["widgets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|widget| {
                    let mut widget = widget.clone();
                    widget["id"] = json!(format!("widget:{}", widget["id"].as_str().unwrap_or_default()));
                    if let Some(query) = widget.get_mut("query").and_then(Value::as_object_mut) {
                        for (named, kept) in [("fieldName", "field"), ("groupByFieldName", "groupByField")] {
                            if let Some(name) = query.remove(named) {
                                query.insert(kept.into(), field(&name));
                            }
                        }
                        if let Some(id) = query.remove("fieldId") {
                            query.insert("field".into(), self::field(doc, &id));
                        }
                        if let Some(Value::Array(filters)) = query.get_mut("filters") {
                            for filter in filters.iter_mut().filter_map(Value::as_object_mut) {
                                if let Some(name) = filter.remove("fieldName") {
                                    filter.insert("field".into(), field(&name));
                                }
                            }
                        }
                        if let Some(Value::Array(columns)) = query.get_mut("columns") {
                            for column in columns.iter_mut() {
                                *column = field(column);
                            }
                        }
                    }
                    widget
                })
                .collect();
            let layout: Vec<Value> = params["layout"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| {
                    let mut item = item.clone();
                    item["widgetId"] = json!(format!("widget:{}", item["widgetId"].as_str().unwrap_or_default()));
                    item
                })
                .collect();
            let mut out = json!({ "title": params["title"], "widgets": widgets, "layout": layout });
            if let Some(table) = params.get("sourceTable") {
                out["sourceTable"] = self::table(doc, table);
            }
            if exists {
                out["id"] = json!(format!("dashboard:{key}"));
                vec![step("dashboard.set", out)]
            } else {
                vec![step("dashboard.add", out)]
            }
        }
        "dashboard.delete" => vec![step("dashboard.delete", json!({ "id": format!("dashboard:{}", params["dashboardId"].as_str().unwrap_or_default()) }))],
        "file.read" => {
            let mut out = Map::new();
            if params.get("tableId").is_some() {
                out.insert("table".into(), table(doc, &params["tableId"]));
            }
            if params.get("viewId").is_some() {
                out.insert("view".into(), view(doc, &params["viewId"]));
            }
            for key in ["limit", "cursor"] {
                if let Some(value) = params.get(key) {
                    out.insert(key.into(), value.clone());
                }
            }
            vec![step("file.read", Value::Object(out))]
        }
        "attachment.add" => {
            let mut out = params.clone();
            out.as_object_mut().unwrap().remove("tableId");
            out["table"] = table(doc, &params["tableId"]);
            vec![step("attachment.add", out)]
        }
        _ => vec![step(command, params.clone())],
    }
}

/// A view's `config`, as the editor gives it, in the members tableView.add and tableView.set take.
fn view_config(doc: &TableDocument, table_id: i64, params: &Value, out: &mut Value) {
    let Some(config) = params.get("config").and_then(Value::as_object) else { return };
    if let Some(filter) = config.get("filterTree").filter(|tree| tree.is_object()) {
        out["filter"] = config_tree(doc, table_id, filter);
    }
    for key in ["sorts", "groups"] {
        if let Some(items) = config.get(key) {
            out[key] = config_sorts(doc, table_id, items);
        }
    }
    for key in ["rowHeight", "frozenColumnCount"] {
        if let Some(value) = config.get(key) {
            out[key] = value.clone();
        }
    }
}

fn config_tree(doc: &TableDocument, table: i64, tree: &Value) -> Value {
    let children: Vec<Value> = tree["children"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|child| match child["kind"].as_str() {
            Some("group") => config_tree(doc, table, child),
            _ => {
                let field = child
                    .get("fieldName")
                    .and_then(Value::as_str)
                    .map(|name| field_named(doc, table, name))
                    .unwrap_or_else(|| field(doc, &child["fieldId"]));
                let mut entry = json!({ "kind": "condition", "field": field, "operator": child["operator"] });
                if !child["value"].is_null() {
                    entry["value"] = child["value"].clone();
                }
                entry
            }
        })
        .collect();
    json!({ "kind": "group", "conjunction": tree["conjunction"].as_str().filter(|word| !word.is_empty()).unwrap_or("and"), "children": children })
}

fn config_sorts(doc: &TableDocument, table: i64, items: &Value) -> Value {
    Value::Array(
        items
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let field = item
                    .get("fieldName")
                    .and_then(Value::as_str)
                    .map(|name| field_named(doc, table, name))
                    .unwrap_or_else(|| field(doc, &item["fieldId"]));
                let direction = item["direction"].as_str().unwrap_or("ascending");
                json!({ "field": field, "direction": direction })
            })
            .collect(),
    )
}
