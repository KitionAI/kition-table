//! What an agent reads of a table file, in the form it writes it back (one way per thing, check
//! 1: a member read is written under the same name, with the same value):
//!
//! - a table `{id, name, title, description?, primaryField?, fields, views}`;
//! - a field `{id, name, title, kind, required?, readonly?, options?, formula?}`, its options as
//!   `field.add` and `field.set` take them (a select's `choices` as `[{name, color?}]`, the ids it
//!   names typed);
//! - a view `{id, title, kind, filter?, sorts?, groups?, rowHeight?, frozenColumnCount?, columns}`,
//!   its settings as `tableView.set` takes them;
//! - a record `{id, values}`, `values` keyed by the field's id, a link's value the linked records'
//!   ids, as `record.set` takes them;
//! - a dashboard `{id, title, sourceTable?, layout, widgets}` as `dashboard.set` takes it.
//!
//! `inspect()` answers every table with its fields, views, record count and first records, and
//! the dashboards, within a budget ([`ROWS_PER_TABLE`], [`ROWS_IN_ALL`], text cut at
//! [`CELL_CHARS`] characters); `file.read` answers the records of a table or a view a page at a
//! time, whole.

use kition_table_file::{Field, FilterTree, Record, Table, TableFile, View};
use serde_json::{Map, Value, json};

use crate::agent_ids::{Kind, of_local, typed};
use crate::query_words::{Condition, Group, Node, SortItem, group_json, sorts_json};

/// The most records `inspect()` lists of one table.
pub const ROWS_PER_TABLE: usize = 20;
/// The most records `inspect()` lists in all.
pub const ROWS_IN_ALL: usize = 100;
/// The most characters of a text value `inspect()` answers; longer ones end in `…`.
pub const CELL_CHARS: usize = 200;
/// The page `file.read` answers without a `limit`, and the largest it takes.
pub const READ_LIMIT: usize = 50;
pub const MAX_READ_LIMIT: usize = 200;
/// The command that lists one table's or view's records.
pub const READ_COMMAND: &str = "file.read";

/// The field options that name another object, with what they name.
pub const OPTION_IDS: &[(&str, Kind)] =
    &[("targetTable", Kind::Table), ("symmetricField", Kind::Field), ("linkField", Kind::Field), ("targetField", Kind::Field)];

fn error(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// A field's typed id.
pub fn field_id(file: &TableFile, field: &Field) -> Value {
    of_local(file, Kind::Field, field.id)
}

/// The document as `inspect()` answers it.
pub fn overview(file: &TableFile) -> Result<Value, String> {
    let mut budget = ROWS_IN_ALL;
    let mut tables = Vec::new();
    for table in file.list_tables().map_err(error)? {
        let limit = budget.min(ROWS_PER_TABLE);
        let mut listed = table_json(file, &table)?;
        let total = usize::try_from(file.count_records(table.id).map_err(error)?).unwrap_or_default();
        let records = if limit == 0 { Vec::new() } else { file.list_records_page(table.id, limit as i64, 0).map_err(error)? };
        budget -= records.len();
        listed["recordCount"] = json!(total);
        listed["records"] = page_json(file, &table.fields, &records, 0, total, json!({ "table": listed["id"].clone() }), true);
        tables.push(listed);
    }
    let dashboards = file.list_dashboards().map_err(error)?.iter().map(|dashboard| dashboard_json(file, dashboard)).collect::<Vec<_>>();
    Ok(json!({ "tables": tables, "dashboards": dashboards }))
}

/// A table with its fields and views.
pub fn table_json(file: &TableFile, table: &Table) -> Result<Value, String> {
    let mut listed = json!({
        "id": of_local(file, Kind::Table, table.id),
        "name": table.name,
        "title": table.title,
        "fields": table.fields.iter().map(|field| field_json(file, field)).collect::<Vec<_>>(),
        "views": table.views.iter().map(|view| view_json(file, table, view)).collect::<Result<Vec<_>, _>>()?,
    });
    if !table.description.is_empty() {
        listed["description"] = json!(table.description);
    }
    if let Some(primary) = table.primary_field_id {
        listed["primaryField"] = of_local(file, Kind::Field, primary);
    }
    Ok(listed)
}

/// A field.
pub fn field_json(file: &TableFile, field: &Field) -> Value {
    let mut listed = json!({ "id": field_id(file, field), "name": field.name, "title": field.title, "kind": field.field_type });
    if field.required {
        listed["required"] = json!(true);
    }
    if field.readonly {
        listed["readonly"] = json!(true);
    }
    let options = options_json(file, &field.options);
    if !options.is_empty() {
        listed["options"] = Value::Object(options);
    }
    if !field.formula.is_empty() {
        listed["formula"] = json!(field.formula);
    }
    listed
}

/// A field's options as an agent writes them: `choices` as `[{name, color?}]`, the objects
/// they name typed.
pub fn options_json(file: &TableFile, options: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    let tones = options.get("choiceTones").and_then(Value::as_object);
    for (key, value) in options {
        if value.is_null() || key == "choiceTones" {
            continue;
        }
        let shown = match key.as_str() {
            "choices" => Value::Array(
                value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|name| {
                        let mut choice = json!({ "name": name });
                        if let Some(color) = name.as_str().and_then(|name| tones?.get(name)).filter(|color| !color.is_null()) {
                            choice["color"] = color.clone();
                        }
                        choice
                    })
                    .collect(),
            ),
            "aiConfig" => {
                let mut config = value.as_object().cloned().unwrap_or_default();
                config.remove("sourceFieldName");
                if let Some(source) = config.get("sourceField").and_then(Value::as_i64) {
                    config.insert("sourceField".into(), of_local(file, Kind::Field, source));
                }
                Value::Object(config)
            }
            other => match OPTION_IDS.iter().find(|(name, _)| *name == other) {
                Some((_, kind)) => match value.as_i64() {
                    Some(local) => of_local(file, *kind, local),
                    None => continue,
                },
                None => value.clone(),
            },
        };
        out.insert(key.clone(), shown);
    }
    out
}

/// A view and its settings.
pub fn view_json(file: &TableFile, table: &Table, view: &View) -> Result<Value, String> {
    let mut listed = json!({ "id": of_local(file, Kind::View, view.id), "title": view.title, "kind": view.view_type });
    let field = |id: i64| of_local(file, Kind::Field, id).as_str().map(str::to_owned).unwrap_or_default();
    if let Some(filter) = filter_of(file, view.id)?
        && !filter.children.is_empty()
    {
        listed["filter"] = group_json(&filter);
    }
    let ordering = |items: Vec<kition_table_file::ViewSort>| -> Vec<SortItem> {
        items.into_iter().map(|item| SortItem { field: field(item.field_id), direction: item.direction }).collect()
    };
    let sorts = ordering(file.list_view_sorts(view.id).map_err(error)?);
    if !sorts.is_empty() {
        listed["sorts"] = sorts_json(&sorts);
    }
    let groups = ordering(file.list_view_groups(view.id).map_err(error)?);
    if !groups.is_empty() {
        listed["groups"] = sorts_json(&groups);
    }
    if let Some(height) = view.config.get("rowHeight").and_then(Value::as_str) {
        listed["rowHeight"] = json!(height);
    }
    if let Some(count) = view.config.get("frozenColumnCount").and_then(Value::as_i64) {
        listed["frozenColumnCount"] = json!(count);
    }
    let layouts = file.list_view_fields(view.id).map_err(error)?;
    let columns: Vec<Value> = table
        .fields
        .iter()
        .map(|field| {
            let mut column = json!({ "field": field_id(file, field) });
            if let Some(layout) = layouts.iter().find(|layout| layout.field_id == field.id) {
                if !layout.visible {
                    column["hidden"] = json!(true);
                }
                if layout.width != kition_table_file::DEFAULT_COLUMN_WIDTH {
                    column["width"] = json!(layout.width);
                }
            }
            column
        })
        .collect();
    listed["columns"] = Value::Array(columns);
    Ok(listed)
}

/// The filter the view `view` holds, in the agent's words.
pub(crate) fn filter_of(file: &TableFile, view: i64) -> Result<Option<Group>, String> {
    let field = |id: i64| of_local(file, Kind::Field, id).as_str().map(str::to_owned).unwrap_or_default();
    Ok(file.load_filter_tree(view).map_err(error)?.map(|tree| group_of(&tree, &field)))
}

/// A stored filter tree in the agent's words.
fn group_of(tree: &FilterTree, field: &dyn Fn(i64) -> String) -> Group {
    Group {
        conjunction: if tree.conjunction == "or" { "or".into() } else { "and".into() },
        children: tree
            .children
            .iter()
            .filter_map(|child| match (&child.group, &child.condition) {
                (Some(group), _) => Some(Node::Group(group_of(group, field))),
                (None, Some(rule)) => Some(Node::Condition(Condition {
                    field: field(rule.field_id),
                    operator: rule.operator.clone(),
                    value: (!rule.value.is_null()).then(|| rule.value.clone()),
                })),
                _ => None,
            })
            .collect(),
    }
}

/// A record: `{id, values}`, values keyed by field id; `cut` cuts long texts (an overview).
pub fn record_json(file: &TableFile, fields: &[Field], record: &Record, cut: bool) -> Value {
    let mut values = Map::new();
    for field in fields {
        let Some(value) = record.values.get(&field.name).filter(|value| !value.is_null()) else { continue };
        let Some(id) = field_id(file, field).as_str().map(str::to_owned) else { continue };
        values.insert(id, value_json(field, value, cut));
    }
    json!({ "id": typed(Kind::Record, &record.row_key), "values": values })
}

/// A value as `record.set` takes it: a link's records by id, text cut when `cut`.
fn value_json(field: &Field, value: &Value, cut: bool) -> Value {
    if field.field_type == "linkToRecord" {
        let linked = value.as_array().into_iter().flatten().filter_map(|item| item.get("rowKey").and_then(Value::as_str));
        return Value::Array(linked.map(|key| json!(typed(Kind::Record, key))).collect());
    }
    if cut { cut_texts(value) } else { value.clone() }
}

/// `value` with every string longer than [`CELL_CHARS`] characters cut, ending in `…`.
fn cut_texts(value: &Value) -> Value {
    match value {
        Value::String(text) if text.chars().count() > CELL_CHARS => Value::String(format!("{}…", text.chars().take(CELL_CHARS).collect::<String>())),
        Value::Array(items) => Value::Array(items.iter().map(cut_texts).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), cut_texts(value))).collect()),
        other => other.clone(),
    }
}

/// The `file.read` parameters that go on after `after` records of `part`.
fn with_cursor(mut part: Value, after: usize) -> Value {
    part["cursor"] = json!(after.to_string());
    part
}

/// Records: `{records, from, to, total, next?}`; `from` and `to` count the listed records from
/// 1 among `total`, and `next` is the `file.read` step for the records after them (`part` names
/// the table or view: `{table}` or `{view}`).
fn page_json(file: &TableFile, fields: &[Field], records: &[Record], offset: usize, total: usize, part: Value, cut: bool) -> Value {
    let listed: Vec<Value> = records.iter().map(|record| record_json(file, fields, record, cut)).collect();
    let mut page = json!({ "records": listed, "total": total });
    if !records.is_empty() {
        page["from"] = json!(offset + 1);
        page["to"] = json!(offset + records.len());
    }
    let after = offset + records.len();
    if after < total {
        page["next"] = json!({ "command": READ_COMMAND, "params": with_cursor(part, after) });
    }
    page
}

/// `file.read {table | view, limit?, cursor?}`: the records of a table (in order) or of a view
/// (those its filter keeps, in its order), whole, as `{table, view?, records, from, to, total,
/// next?}`. A page holds at most `limit` records and no more than fit in what an agent is given of
/// one step ([`kition_kit::paging`]), so that `to` and `next` speak of the records it got.
pub fn read(file: &TableFile, params: &Value) -> Result<Value, String> {
    let table_id = params.get("table").map(|value| crate::agent_ids::local(file, Kind::Table, value, "table")).transpose()?;
    let view_id = params.get("view").map(|value| crate::agent_ids::local(file, Kind::View, value, "view")).transpose()?;
    let table_id = match (table_id, view_id) {
        (Some(_), Some(_)) => {
            return Err(
                "file.read names a table or a view, not both: `{table}` reads the table's records in order, `{view}` the ones the view shows".into(),
            );
        }
        (Some(table), None) => table,
        (None, Some(view)) => crate::agent_ids::owner(file, Kind::View, view).ok_or("the view has no table")?,
        (None, None) => return Err("file.read names a table (`table: \"table:…\"`) or a view (`view: \"view:…\"`)".into()),
    };
    let limit = match params.get("limit") {
        None => READ_LIMIT,
        Some(value) => value
            .as_u64()
            .and_then(|limit| usize::try_from(limit).ok())
            .filter(|limit| (1..=MAX_READ_LIMIT).contains(limit))
            .ok_or_else(|| format!("`limit` is {value}: a whole number from 1 to {MAX_READ_LIMIT}"))?,
    };
    let offset = match params.get("cursor") {
        None => 0,
        Some(value) => value
            .as_str()
            .and_then(|cursor| cursor.parse::<usize>().ok())
            .ok_or_else(|| format!("`cursor` is {value}: the `next.params.cursor` of a previous answer, such as \"50\""))?,
    };
    let table = file.get_table(table_id).map_err(error)?;
    let records = kition_table_arrange::view_records(file, table.id, view_id)?;
    let total = records.len();
    let page: Vec<Record> = records.into_iter().skip(offset).take(limit).collect();
    let part = match view_id {
        Some(view) => json!({ "view": of_local(file, Kind::View, view) }),
        None => json!({ "table": of_local(file, Kind::Table, table.id) }),
    };
    let answer = |records: &[Record]| {
        let mut answer = page_json(file, &table.fields, records, offset, total, part.clone(), false);
        answer["table"] = of_local(file, Kind::Table, table.id);
        if let Some(view) = view_id {
            answer["view"] = of_local(file, Kind::View, view);
        }
        answer
    };
    let mut whole = answer(&page);
    let listed = whole["records"].take();
    // The answer without its records, as a page that is not the last says it.
    whole["next"] = json!({ "command": READ_COMMAND, "params": with_cursor(part.clone(), total) });
    let fitting = kition_kit::paging::fitting(&whole, listed.as_array().map(Vec::as_slice).unwrap_or_default());
    Ok(answer(&page[..fitting.min(page.len())]))
}

/// A dashboard as `dashboard.set` takes it: its widgets' and layout's ids typed, their queries'
/// fields by id.
pub fn dashboard_json(file: &TableFile, dashboard: &kition_table_file::Dashboard) -> Value {
    let source = dashboard.config.get("sourceTable").and_then(Value::as_i64);
    let fields: Vec<Field> = source.and_then(|table| file.get_table(table).ok()).map(|table| table.fields).unwrap_or_default();
    let by_name = |name: &Value| -> Value {
        name.as_str().and_then(|name| fields.iter().find(|field| field.name == name)).map_or(Value::Null, |field| field_id(file, field))
    };
    let mut widgets: Vec<(String, Value)> = dashboard.widgets.iter().map(|(key, widget)| (key.clone(), widget.clone())).collect();
    widgets.sort_by(|a, b| a.0.cmp(&b.0));
    let widgets: Vec<Value> = widgets
        .into_iter()
        .map(|(key, widget)| {
            let mut out = Map::new();
            out.insert("id".into(), json!(typed(Kind::Widget, &key)));
            for (member, value) in widget.as_object().into_iter().flatten() {
                if member == "id" {
                    continue;
                }
                let value = if member == "query" { query_json(value, &by_name) } else { value.clone() };
                out.insert(member.clone(), value);
            }
            Value::Object(out)
        })
        .collect();
    let layout: Vec<Value> = dashboard
        .config
        .get("layout")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| {
            let mut item = item.clone();
            if let Some(key) = item.get("widgetId").and_then(Value::as_str).map(str::to_owned) {
                item["widgetId"] = json!(typed(Kind::Widget, &key));
            }
            item
        })
        .collect();
    let mut listed = json!({ "id": typed(Kind::Dashboard, &dashboard.id), "title": dashboard.name, "layout": layout, "widgets": widgets });
    if let Some(table) = source {
        listed["sourceTable"] = of_local(file, Kind::Table, table);
    }
    listed
}

/// A widget's query with its fields by id: `field`, `groupByField`, each filter's `field`,
/// `columns`.
fn query_json(query: &Value, by_name: &dyn Fn(&Value) -> Value) -> Value {
    let Some(map) = query.as_object() else { return query.clone() };
    let mut out = Map::new();
    for (key, value) in map {
        match key.as_str() {
            "fieldName" => {
                out.insert("field".into(), by_name(value));
            }
            "groupByFieldName" => {
                out.insert("groupByField".into(), by_name(value));
            }
            "filters" => {
                let filters = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|filter| {
                        let mut filter = filter.as_object().cloned().unwrap_or_default();
                        if let Some(name) = filter.remove("fieldName") {
                            filter.insert("field".into(), by_name(&name));
                        }
                        Value::Object(filter)
                    })
                    .collect();
                out.insert(key.clone(), Value::Array(filters));
            }
            "columns" => {
                out.insert(key.clone(), Value::Array(value.as_array().into_iter().flatten().map(by_name).collect()));
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(out)
}
