//! The commands an agent runs, each the one way to do its thing (one way per thing, the agent
//! interface standard, kition-sdk `docs/standards/agent-interface.md`): what each takes
//! ([`input_schema`]), what it answers, and how it runs on the engine's requests (the editor's
//! path, `kition-table-api`, which keeps its integer ids and field names).
//!
//! An agent names every object by its typed id ([`crate::agent_ids`]) in the command's own
//! parameters: `id` for the one object a command changes, `ids` for several, `table` (or `view`)
//! for where a new object goes, `before` for the neighbour a new or moved object goes before.
//! Record values are keyed by the field's id, as `table_inspect` and `file.read` read them.
//! Every other command of the kit is the editor's (`agent.editorOnly` in `kit.json`, each with
//! the command here that does it).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use kition_table_arrange::filter::{active, editor_operators};
use kition_table_file::{ObjectKind, TableFile};
use serde_json::{Map, Value, json};

use crate::TableDocument;
use crate::agent_ids::{Kind, bare, local, of_local, owner, typed};
use crate::agent_read::{OPTION_IDS, dashboard_json, field_json, table_json, view_json};
use crate::query_words::{self, Condition, Group, Node};

/// The commands an agent runs.
pub const COMMANDS: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "table.add",
    "table.set",
    "table.delete",
    "field.add",
    "field.set",
    "field.delete",
    "field.duplicate",
    "field.move",
    "tableView.add",
    "tableView.set",
    "tableView.delete",
    "record.add",
    "record.set",
    "record.delete",
    "record.move",
    "record.duplicate",
    "record.history",
    "file.read",
    "file.import",
    "attachment.add",
    "attachment.get",
    "dashboard.add",
    "dashboard.set",
    "dashboard.delete",
];

/// The commands this module adds to the engine's requests.
pub const NEW_COMMANDS: &[&str] = &["field.move", "record.move", "record.duplicate", "dashboard.add"];

/// Whether `command` is one an agent runs (and so takes the agent's form).
pub fn offered(command: &str) -> bool {
    COMMANDS.contains(&command)
}

/// A view's row heights.
pub const ROW_HEIGHTS: [&str; 4] = ["short", "medium", "tall", "extraTall"];

/// The kinds of a dashboard's widgets, and what their queries count.
const WIDGET_KINDS: [&str; 5] = ["metric", "bar", "line", "pie", "table"];
const WIDGET_AGGREGATIONS: [&str; 2] = ["count", "countTrue"];

fn id_param(kind: Kind, what: &str, required: bool) -> Value {
    let mut node = json!({ "type": "string", "description": format!("{what}, by its id (`{}:…`).", kind.word()) });
    if required {
        node["required"] = json!(true);
    }
    node
}

fn ids_param(kind: Kind, what: &str) -> Value {
    json!({ "type": "array", "required": true, "items": { "type": "string" }, "description": format!("{what}, by their ids (`{}:…`).", kind.word()) })
}

fn before_param(kind: Kind) -> Value {
    json!({ "type": "string", "description": format!("The {} it goes before, by its id (`{}:…`); left out, at the end.", kind.word(), kind.word()) })
}

fn text(description: &str, required: bool) -> Value {
    let mut node = json!({ "type": "string", "description": description });
    if required {
        node["required"] = json!(true);
    }
    node
}

const COLOR: &str = "A colour, `{\"preset\": \"<name>\"}` with a name of green, blue, yellow, red, purple or gray.";

fn color_schema(what: &str) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": format!("{what} {COLOR}"),
        "properties": { "preset": { "type": "string", "required": true, "enum": kition_table_file::kdm::cells::TONES } },
    })
}

/// A field's `options`, member by member (R10).
fn options_schema() -> Value {
    let field = |text: &str| json!({ "type": "string", "description": format!("{text}, by its id (`field:…`).") });
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "The settings of the field's kind; only the members its kind reads matter. Written as table_inspect reads them; a new `options` replaces the old whole.",
        "properties": {
            "choices": {
                "type": "array",
                "description": "singleSelect, multiSelect: the values to choose from, in order, each `{name, color?}`. A choice renamed in place keeps its records' values.",
                "items": { "type": "object", "additionalProperties": false, "properties": {
                    "name": { "type": "string", "required": true, "description": "The value." },
                    "color": color_schema("Its colour; left out, one by its name."),
                } },
            },
            "columnTone": color_schema("Every kind: the column's colour in the editor; left out, one by the field's kind."),
            "targetTable": { "type": "string", "description": "linkToRecord: the table whose records it links to, by its id (`table:…`)." },
            "allowMultiple": { "type": "boolean", "description": "linkToRecord: false links one record per value; left out, several." },
            "symmetricField": field("linkToRecord: the link field of the target table that links back"),
            "linkField": field("lookup, rollup: the linkToRecord field of this table to follow"),
            "targetField": field("lookup, rollup: the field of the linked records to read; a rollup without it counts the linked records"),
            "multiValueMode": { "type": "string", "enum": ["list", "concatenate"], "description": "lookup: `list` reads the values as a list (left out), `concatenate` as one text." },
            "aggregation": { "type": "string", "enum": query_words::AGGREGATIONS, "description": "rollup: how the linked values combine." },
            "max": { "type": "integer", "description": "rating: the highest rating, 1 to 10; left out, 5." },
            "icon": { "type": "string", "enum": ["star", "heart", "thumbs"], "description": "rating: the symbol; left out, star." },
            "dateFormat": { "type": "string", "enum": [
                "yearMonthDaySlash", "yearMonthDayTimeSlash", "yearMonthDayTimeZoneSlash", "yearMonthDayDash", "yearMonthDayTimeDash",
                "yearMonthDayTimeZoneDash", "monthDayDash", "monthDayYearSlash", "dayMonthYearSlash",
            ], "description": "date, datetime: how the editor shows the value; the value itself does not change." },
            "showAs": { "type": "string", "enum": ["text", "markdown"], "description": "longText: shown as plain text or as rendered Markdown." },
            "label": { "type": "string", "description": "button: its text; left out, the field's title." },
            "action": {
                "description": "button: what it does, {\"kind\": \"openUrl\", \"url\"} or {\"kind\": \"runWorkflow\", \"workflowId\"}.",
                "oneOf": [
                    { "type": "object", "additionalProperties": false, "properties": {
                        "kind": { "type": "string", "required": true, "const": "openUrl" },
                        "url": { "type": "string", "required": true, "description": "The address it opens." },
                    } },
                    { "type": "object", "additionalProperties": false, "properties": {
                        "kind": { "type": "string", "required": true, "const": "runWorkflow" },
                        "workflowId": { "type": "integer", "required": true, "description": "The workflow it runs, by the host's number." },
                    } },
                ],
            },
            "description": { "type": "string", "description": "Every kind: a note about the field the editor shows." },
            "aiConfig": {
                "type": "object",
                "additionalProperties": true,
                "description": "ai (and text, longText or attachment fields a model fills): what the model does: `kind`, `sourceField` (the field it reads, by its id), `prompt`, `targetLanguage`, `categories`, and the instructions of its kind. Members it does not name are kept as given.",
                "properties": ai_config_properties(),
            },
        },
    })
}

/// The members of a field's `aiConfig` the engine reads, each in the one form it reads
/// (`kition_table_ai::parse_config`), so a value it would read as empty or as its default is
/// refused instead.
fn ai_config_properties() -> Value {
    let words = |description: &str| json!({ "type": "string", "description": description });
    json!({
        "kind": { "type": "string", "enum": kition_table_ai::ACTIONS, "description": "What the model does." },
        "sourceField": { "type": "string", "description": "The field the model reads, by its id (`field:…`)." },
        "prompt": words("customize, textGeneration, imageCustomization: the instruction."),
        "targetLanguage": words("translate: the language it translates into."),
        "extractInstruction": words("extract: what it takes out of the source."),
        "improveInstruction": words("improve: how it improves the source."),
        "summaryInstruction": words("summarize: how it summarizes the source."),
        "requirements": words("Further requirements of the answer."),
        "schema": words("extract: the form of what it takes out."),
        "categories": { "type": "array", "items": { "type": "string" }, "description": "classify: the categories, at least two." },
        "maxWords": { "type": "integer", "minimum": 1, "description": "summarize: the most words of a summary, from 1." },
        "n": {
            "type": "integer",
            "minimum": 1,
            "maximum": kition_table_ai::MAX_IMAGE_COUNT,
            "description": format!("imageGeneration, imageCustomization: how many pictures, 1 to {}.", kition_table_ai::MAX_IMAGE_COUNT),
        },
        "quality": { "type": "string", "enum": kition_table_ai::IMAGE_QUALITIES, "description": "imageGeneration, imageCustomization: the pictures' quality." },
        "aspectRatio": { "type": "string", "description": format!("imageGeneration, imageCustomization: the pictures' shape, width:height, one of {}.", kition_table_ai::ASPECT_RATIOS.join(", ")) },
        "resolution": { "type": "string", "description": format!("imageGeneration, imageCustomization: the pictures' resolution, one of {}.", kition_table_ai::RESOLUTIONS.join(", ")) },
        "imageUseCase": { "type": "string", "enum": kition_table_ai::image_prompt::USE_CASES, "description": "imageGeneration, imageCustomization: what the pictures are for." },
        "runtimeModel": words("The model it asks; left out, the host's."),
        "enabled": { "type": "boolean", "description": "false turns the model off for the field." },
        "autoUpdate": { "type": "boolean", "description": "The editor fills a record's value again when its source changes." },
    })
}

fn field_kind_schema() -> Value {
    json!({ "type": "string", "enum": kition_table_file::FIELD_TYPES, "description": "The field's kind; left out, text. There is no email or phone kind: use text, or url for a link to open." })
}

fn view_settings(params: &mut Map<String, Value>) {
    params.insert("filter".into(), query_words::group_schema("The records the view shows: an empty group (`children: []`) shows them all."));
    params.insert("sorts".into(), query_words::sorts_schema("The order the view shows its records in."));
    params.insert("groups".into(), query_words::sorts_schema("How the view groups its records (a kanban view's columns are its first group)."));
    params.insert("rowHeight".into(), json!({ "type": "string", "enum": ROW_HEIGHTS, "description": "The rows' height in a grid view." }));
    params.insert(
        "frozenColumnCount".into(),
        json!({ "type": "integer", "description": "How many columns, from the first, stay in view while scrolling sideways; 0 for none." }),
    );
    params.insert(
        "columns".into(),
        json!({
            "type": "array",
            "description": "The columns' settings, as table_inspect reads them: a listed column takes exactly what its entry says (left out: shown, the default width), a column not listed keeps its settings. The columns' order is the table's fields' order (field.move).",
            "items": { "type": "object", "additionalProperties": false, "properties": {
                "field": { "type": "string", "required": true, "description": "The column's field, by its id (`field:…`)." },
                "hidden": { "type": "boolean", "description": "true hides the column in this view; left out, shown." },
                "width": { "type": "integer", "unit": "px", "description": "The column's width, 40 to 1200; left out, the default (180)." },
            } },
        }),
    );
}

fn values_schema(required: bool) -> Value {
    let mut node = json!({
        "type": "object",
        "additionalProperties": true,
        "description": "The record's values, keyed by the field's id (`field:…`), each as table_inspect reads it: text, a number, true or false, a date `YYYY-MM-DD`, a select's choice name (a list of names for multiSelect), a link's records as a list of record ids (`[]` unlinks), an attachment as the values attachment.add answers. `null` clears a value (record.set). Computed fields (formula, lookup, rollup) are not written.",
    });
    if required {
        node["required"] = json!(true);
    }
    node
}

fn new_field_properties() -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("title".into(), text("The field's title, the name people see.", true));
    params.insert("name".into(), text("The field's key in formulas (`{name}`): lowercase ASCII letters, digits and `_`, starting with a letter; left out, made from the title. It is set once.", false));
    params.insert("kind".into(), field_kind_schema());
    params.insert("required".into(), json!({ "type": "boolean", "description": "A record needs a value." }));
    params.insert("readonly".into(), json!({ "type": "boolean", "description": "Values are not written by hand." }));
    params.insert("options".into(), options_schema());
    params.insert("formula".into(), text("formula: the expression, naming fields by their `name` in braces (`{price} * {quantity}`).", false));
    params
}

/// The parameters of an agent's command (a `ParameterSchemaSpec`, KHP A5), or `None` for a
/// command an agent does not run.
pub fn input_schema(command: &str) -> Option<Value> {
    static SCHEMAS: OnceLock<std::collections::HashMap<&'static str, Value>> = OnceLock::new();
    SCHEMAS.get_or_init(|| COMMANDS.iter().map(|command| (*command, build_schema(command))).collect()).get(command).cloned()
}

fn build_schema(command: &str) -> Value {
    let mut params = Map::new();
    match command {
        "edit.undo" | "edit.redo" => {
            // The host gives it: an agent's step undoes and redoes only the agent's own steps
            // (Kition closes `edit.undo#scope` to agents in every kit, and `run_agent` refuses an
            // agent `person`). `kit.json` does not name it: the editor would then refuse the host's
            // own `agent` too.
            params.insert(
                "scope".into(),
                json!({ "type": "string", "enum": ["agent", "person"], "description": "Whose steps: the host gives `agent` for an agent's call." }),
            );
        }
        "table.add" => {
            params.insert("title".into(), text("The table's title.", true));
            params.insert("name".into(), text("The table's key: lowercase ASCII letters, digits and `_`, starting with a letter; left out, made from the title. It is set once.", false));
            params.insert("description".into(), text("What the table holds.", false));
            params.insert(
                "fields".into(),
                json!({ "type": "array", "description": "Its fields, in order; the first names the records (the primary field). Left out: one text field, Title.", "items": { "type": "object", "additionalProperties": false, "properties": new_field_properties() } }),
            );
            params.insert(
                "views".into(),
                json!({ "type": "array", "description": "Its views; left out, one grid view, All. Give their settings with tableView.set.", "items": { "type": "object", "additionalProperties": false, "properties": {
                    "title": text("The view's title.", true),
                    "kind": { "type": "string", "enum": kition_table_file::VIEW_TYPES, "description": "grid (left out), kanban, calendar or gallery." },
                } } }),
            );
        }
        "table.set" => {
            params.insert("id".into(), id_param(Kind::Table, "The table", true));
            params.insert("title".into(), text("Its new title.", false));
            params.insert("description".into(), text("Its new description.", false));
            params.insert("primaryField".into(), id_param(Kind::Field, "The field of the table that names its records", false));
        }
        "table.delete" => {
            params.insert("id".into(), id_param(Kind::Table, "The table, with its fields, views and records", true));
        }
        "field.add" => {
            params.insert("table".into(), id_param(Kind::Table, "The table it goes in", true));
            params.extend(new_field_properties());
            params.insert("title".into(), text("The field's title, the name people see; left out, one the engine gives.", false));
            params.insert("before".into(), before_param(Kind::Field));
        }
        "field.set" => {
            params.insert("id".into(), id_param(Kind::Field, "The field", true));
            let mut changed = new_field_properties();
            changed.remove("name");
            changed.insert("title".into(), text("Its new title.", false));
            params.extend(changed);
        }
        "field.delete" => {
            params.insert("id".into(), id_param(Kind::Field, "The field, with its values", true));
        }
        "field.duplicate" => {
            params.insert(
                "id".into(),
                id_param(
                    Kind::Field,
                    "The field whose kind, options and formula the copy takes (it goes after it, titled with \"copy\", without values)",
                    true,
                ),
            );
        }
        "field.move" => {
            params.insert("ids".into(), ids_param(Kind::Field, "The fields to move, of one table, in the order they take"));
            params.insert("before".into(), before_param(Kind::Field));
        }
        "tableView.add" => {
            params.insert("table".into(), id_param(Kind::Table, "The table it shows", true));
            params.insert("title".into(), text("The view's title.", true));
            params.insert(
                "kind".into(),
                json!({ "type": "string", "enum": kition_table_file::VIEW_TYPES, "description": "grid (left out), kanban, calendar or gallery." }),
            );
            view_settings(&mut params);
        }
        "tableView.set" => {
            params.insert("id".into(), id_param(Kind::View, "The view", true));
            params.insert("title".into(), text("Its new title.", false));
            params.insert(
                "kind".into(),
                json!({ "type": "string", "enum": kition_table_file::VIEW_TYPES, "description": "grid, kanban, calendar or gallery." }),
            );
            view_settings(&mut params);
        }
        "tableView.delete" => {
            params.insert("id".into(), id_param(Kind::View, "The view (the records stay)", true));
        }
        "record.add" => {
            params.insert("table".into(), id_param(Kind::Table, "The table they go in", true));
            params.insert(
                "records".into(),
                json!({ "type": "array", "required": true, "description": "The new records, in order, each `{values}`.", "items": { "type": "object", "additionalProperties": false, "properties": { "values": values_schema(true) } } }),
            );
            params.insert("before".into(), before_param(Kind::Record));
        }
        "record.set" => {
            params.insert(
                "records".into(),
                json!({ "type": "array", "required": true, "description": "The records to change, each `{id, values}` as table_inspect and file.read read them; values not given stay.", "items": { "type": "object", "additionalProperties": false, "properties": {
                    "id": id_param(Kind::Record, "The record", true),
                    "values": values_schema(true),
                } } }),
            );
        }
        "record.delete" => {
            params.insert("ids".into(), ids_param(Kind::Record, "The records, with their links"));
        }
        "record.move" => {
            params.insert("ids".into(), ids_param(Kind::Record, "The records to move, of one table, in the order they take"));
            params.insert("before".into(), before_param(Kind::Record));
        }
        "record.duplicate" => {
            params.insert("ids".into(), ids_param(Kind::Record, "The records to copy, of one table; the copies go in this order"));
            params.insert("before".into(), before_param(Kind::Record));
        }
        "record.history" => {
            params.insert("id".into(), id_param(Kind::Record, "The record", true));
            params.insert("limit".into(), json!({ "type": "integer", "description": "At most how many entries, 1 to 200; left out, 50. A page holds no more than fit in one answer." }));
            params.insert("cursor".into(), text("Where to go on: the `next.params.cursor` of a previous answer.", false));
        }
        "file.read" => {
            params.insert("table".into(), id_param(Kind::Table, "The table whose records to read, in order", false));
            params.insert(
                "view".into(),
                id_param(Kind::View, "Instead of `table`: the view whose records to read, those its filter keeps, in its order", false),
            );
            params.insert("limit".into(), json!({ "type": "integer", "description": "At most how many records, 1 to 200; left out, 50. A page holds no more than fit in one answer." }));
            params.insert("cursor".into(), text("Where to go on: the `next.params.cursor` of a previous answer.", false));
        }
        "file.import" => return crate::common::import_input_schema(),
        "attachment.add" => {
            params.insert("table".into(), id_param(Kind::Table, "The table whose records will hold it", true));
            params.insert("name".into(), text("The file's name.", true));
            params.insert("mimeType".into(), text("The file's media type, such as image/png.", true));
            params.insert("data".into(), text("The file's bytes, base64.", true));
        }
        "attachment.get" => {
            params.insert("hash".into(), text("The attachment's SHA-256, as its `url` names it after `kition-blob:`.", true));
        }
        "dashboard.add" | "dashboard.set" => {
            if command == "dashboard.set" {
                params.insert("id".into(), id_param(Kind::Dashboard, "The dashboard; members not given stay", true));
            }
            params.insert("title".into(), text("The dashboard's title.", command == "dashboard.add"));
            params.insert("sourceTable".into(), id_param(Kind::Table, "The table its widgets count", false));
            params.insert("widgets".into(), widgets_schema());
            params.insert(
                "layout".into(),
                json!({ "type": "array", "description": "Where each widget is, on a grid counted from 0: `{widgetId, x, y, width, height}`, the widget by its id.", "items": { "type": "object", "additionalProperties": false, "properties": {
                    "widgetId": { "type": "string", "required": true, "description": "The widget, by its id (`widget:…`)." },
                    "x": { "type": "integer", "required": true }, "y": { "type": "integer", "required": true },
                    "width": { "type": "integer", "required": true }, "height": { "type": "integer", "required": true },
                    "minWidth": { "type": "integer" }, "minHeight": { "type": "integer" },
                } } }),
            );
        }
        "dashboard.delete" => {
            params.insert("id".into(), id_param(Kind::Dashboard, "The dashboard (the tables stay)", true));
        }
        _ => {}
    }
    Value::Object(params)
}

fn widgets_schema() -> Value {
    let field = |text: &str| json!({ "type": "string", "description": format!("{text}, by its id (`field:…`).") });
    json!({
        "type": "array",
        "description": "Its widgets (the whole list: a widget left out is removed).",
        "items": { "type": "object", "additionalProperties": false, "properties": {
            "id": { "type": "string", "required": true, "description": "The widget's id, `widget:<key>`: a new widget's key is yours to choose (letters, digits, `-`, `_`)." },
            "title": { "type": "string", "required": true },
            "description": { "type": "string" },
            "kind": { "type": "string", "required": true, "enum": WIDGET_KINDS },
            "query": { "type": "object", "required": true, "additionalProperties": false, "description": "What it counts, in the dashboard's sourceTable.", "properties": {
                "aggregation": { "type": "string", "required": true, "enum": WIDGET_AGGREGATIONS, "description": "`count` counts records; `countTrue` the records whose `field` (a checkbox) is true." },
                "field": field("The field it reads"),
                "groupByField": field("The field whose values make its bars, lines or slices"),
                "filters": { "type": "array", "description": "The records it counts.", "items": { "type": "object", "additionalProperties": false, "properties": {
                    "field": field("The field compared"),
                    "operator": { "type": "string", "required": true, "enum": kition_table_file::WIDGET_FILTER_OPERATORS },
                    "value": { "type": "json", "description": "What it compares with (for a date field a day, `2026-06-13`; a picture counts a time on its day in UTC, the editor on the day it shows there); left out for isEmpty and isNotEmpty." },
                } } },
                "columns": { "type": "array", "items": { "type": "string" }, "description": "A table widget's columns, by field id." },
                "limit": { "type": "integer", "description": "A table widget's most rows." },
            } },
            "config": { "type": "object", "additionalProperties": false, "properties": {
                "valueLabel": { "type": "string" },
                "color": color_schema("Its colour."),
                "categoryOrder": { "type": "array", "items": { "type": "string" } },
            } },
        } },
    })
}

/// `node`, a parameter's schema, as the answer that reads the same thing back: the same members
/// and types (one way per thing), every object open, since a file made elsewhere may hold members
/// the agent does not write, and nothing required.
fn read_back(node: &Value) -> Value {
    match node {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| key.as_str() != "required")
                .map(|(key, value)| {
                    let value = match key.as_str() {
                        "additionalProperties" => Value::Bool(true),
                        "properties" => {
                            Value::Object(value.as_object().into_iter().flatten().map(|(name, inner)| (name.clone(), read_back(inner))).collect())
                        }
                        "items" => read_back(value),
                        "oneOf" => Value::Array(value.as_array().into_iter().flatten().map(read_back).collect()),
                        _ => value.clone(),
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

fn answer_text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn answer_int(description: &str) -> Value {
    json!({ "type": "integer", "description": description })
}

/// An object the answer always lists exactly: these members and no others.
fn answer_shape(description: &str, properties: Value) -> Value {
    json!({ "type": "object", "additionalProperties": false, "description": description, "properties": properties })
}

/// A field as the agent reads it ([`field_json`]).
fn field_answer_schema() -> Value {
    answer_shape(
        "The field, as table_inspect reads it and field.set takes it.",
        json!({
            "id": answer_text("The field's id (`field:…`)."),
            "name": answer_text("Its key in formulas."),
            "title": answer_text("Its title."),
            "kind": { "type": "string", "enum": kition_table_file::FIELD_TYPES, "description": "Its kind." },
            "required": { "type": "boolean", "description": "true when a record needs a value; left out, false." },
            "readonly": { "type": "boolean", "description": "true when values are not written by hand; left out, false." },
            "options": read_back(&options_schema()),
            "formula": answer_text("A formula field's expression."),
        }),
    )
}

/// A view as the agent reads it ([`view_json`]).
fn view_answer_schema() -> Value {
    let mut settings = Map::new();
    view_settings(&mut settings);
    let mut properties = json!({
        "id": answer_text("The view's id (`view:…`)."),
        "title": answer_text("Its title."),
        "kind": { "type": "string", "enum": kition_table_file::VIEW_TYPES, "description": "Its kind." },
    });
    for (key, node) in settings {
        properties[key.as_str()] = read_back(&node);
    }
    properties["columns"]["description"] =
        json!("Every column, in the table's fields' order: its field, `hidden` when hidden, `width` when not the default.");
    answer_shape("The view, as table_inspect reads it and tableView.set takes it.", properties)
}

/// A table as the agent reads it ([`table_json`]).
fn table_answer_schema() -> Value {
    answer_shape(
        "The table with its fields and views, as table_inspect reads it.",
        json!({
            "id": answer_text("The table's id (`table:…`)."),
            "name": answer_text("Its internal name."),
            "title": answer_text("Its title."),
            "description": answer_text("Its description; left out when it has none."),
            "primaryField": answer_text("The field that names its records, by its id; left out when it has none."),
            "fields": { "type": "array", "items": field_answer_schema(), "description": "Its fields, in order." },
            "views": { "type": "array", "items": view_answer_schema(), "description": "Its views, in order." },
        }),
    )
}

/// A dashboard as the agent reads it ([`dashboard_json`]).
fn dashboard_answer_schema() -> Value {
    let set = build_schema("dashboard.set");
    let layout = &set["layout"];
    answer_shape(
        "The dashboard, as table_inspect reads it and dashboard.set takes it.",
        json!({
            "id": answer_text("The dashboard's id (`dashboard:…`)."),
            "title": answer_text("Its title."),
            "sourceTable": answer_text("The table its widgets count in, by its id; left out when it has none."),
            "layout": read_back(layout),
            "widgets": read_back(&widgets_schema()),
        }),
    )
}

/// A page of records as `file.read` answers it ([`crate::agent_read::read`]).
fn records_answer_schema() -> Value {
    json!({
        "table": answer_text("The table read, by its id."),
        "view": answer_text("The view read, by its id; left out when the call named a table."),
        "records": {
            "type": "array",
            "description": "The records, whole, in the table's or the view's order.",
            "items": answer_shape("A record, as record.set takes it.", json!({
                "id": answer_text("The record's id (`record:…`)."),
                "values": read_back(&values_schema(false)),
            })),
        },
        "total": answer_int("How many records the table has, or the view shows."),
        "from": answer_int("The first listed record, counted from 1 among `total`; left out when none is listed."),
        "to": answer_int("The last listed record, counted from 1 among `total`; left out when none is listed."),
        "next": answer_shape("The call that reads the records after these; left out after the last.", json!({
            "command": { "type": "string", "enum": [crate::agent_read::READ_COMMAND] },
            "params": answer_shape("Its parameters.", json!({
                "table": answer_text("The table, by its id."),
                "view": answer_text("The view, by its id."),
                "cursor": answer_text("Where the next page starts."),
            })),
        })),
    })
}

/// What an agent command answers, as its output declaration (KHP A1 `output.schema`): the members
/// of the answer the command builds, and `error` beside them for a failed call (A18).
pub fn output_schema(command: &str) -> Option<Value> {
    let ids =
        || json!({ "ids": { "type": "array", "items": { "type": "string" }, "description": "The records, by their ids (`record:…`), in order." } });
    let mut properties = match command {
        "edit.undo" | "edit.redo" => {
            json!({ "done": { "type": "boolean", "description": "true when a step was taken back (undo) or put back (redo); false when there was none." } })
        }
        "table.add" | "table.set" => table_answer_schema()["properties"].clone(),
        "field.add" | "field.set" | "field.duplicate" => field_answer_schema()["properties"].clone(),
        "tableView.add" | "tableView.set" => view_answer_schema()["properties"].clone(),
        "dashboard.add" | "dashboard.set" => dashboard_answer_schema()["properties"].clone(),
        "record.add" | "record.set" | "record.duplicate" => ids(),
        "table.delete" | "field.delete" | "field.move" | "tableView.delete" | "record.delete" | "record.move" | "dashboard.delete" => json!({}),
        "record.history" => json!({
            "entries": {
                "type": "array",
                "description": "The record's changes, newest first.",
                "items": answer_shape("One change.", json!({
                    "action": { "type": "string", "enum": ["create", "update", "delete"], "description": "What happened." },
                    "actor": answer_text("Who made the change: the person (`person:…`), or the agent acting for them (`agent:…`); empty for a change the kit made itself."),
                    "createdAt": answer_int("When, in Unix milliseconds."),
                    "field": answer_text("The field changed, by its id; left out for a create or a delete."),
                    "before": { "type": "json", "description": "The value before (the record's values by field id for a delete); left out for a create or an empty value." },
                    "after": { "type": "json", "description": "The value after (the record's values by field id for a create); left out for a delete or a cleared value." },
                })),
            },
            "total": answer_int("How many changes the record has."),
            "next": answer_shape("The call that reads the changes after these; left out after the last.", json!({
                "command": { "type": "string", "enum": ["record.history"] },
                "params": answer_shape("Its parameters.", json!({
                    "id": answer_text("The record, by its id."),
                    "cursor": answer_text("Where the next page starts."),
                })),
            })),
        }),
        "file.read" => records_answer_schema(),
        "file.import" => json!({
            "table": answer_text("The table written, by its id."),
            "rowsCreated": answer_int("Records created."),
            "rowsUpdated": answer_int("Records changed."),
            "rowsSkipped": answer_int("Rows left out."),
            "fieldsCreated": answer_int("Fields created."),
            "warnings": { "type": "array", "items": crate::agent::import_warning(), "description": "What the import noticed." },
        }),
        "attachment.add" => json!({
            "url": answer_text("Where the file is kept, `kition-blob:<sha256>`."),
            "name": answer_text("The file's name."),
            "mimeType": answer_text("The file's media type."),
            "sizeBytes": answer_int("The file's size in bytes."),
            "sha256": answer_text("The file's SHA-256, hex."),
        }),
        "attachment.get" => json!({
            "hash": answer_text("The file's SHA-256, hex."),
            "name": answer_text("The file's name."),
            "mimeType": answer_text("The file's media type."),
            "sizeBytes": answer_int("The file's size in bytes."),
            "data": answer_text("The file's bytes, standard base64."),
        }),
        _ => return None,
    };
    properties["error"] = crate::agent::error_spec();
    let description = if properties.as_object().is_some_and(|members| members.len() == 1) {
        "Nothing beyond success: `{}`, or `error` when the call failed (A18)."
    } else {
        "What the command made, changed or read, in the form an agent writes it back; `error` instead when the call failed (A18)."
    };
    Some(json!({ "type": "object", "additionalProperties": false, "description": description, "properties": properties }))
}

/// What each agent command does, for people and models choosing one.
pub fn describe(command: &str) -> Option<&'static str> {
    Some(match command {
        "edit.undo" => "Takes back your own last step; a person's later steps stay.",
        "edit.redo" => "Puts back your own last undone step.",
        "table.add" => "Creates a table with its fields (the first names the records) and views; answers it as table_inspect reads it, with the ids.",
        "table.set" => "Changes a table's title, description or primary field.",
        "table.delete" => "Deletes a table with its fields, views and records, and every link to its records.",
        "field.add" => "Adds a field to a table, at the end or before another; answers it with its id.",
        "field.set" => "Changes a field's title, kind, options, formula or flags; values stored stay when the kind changes.",
        "field.delete" => "Deletes a field and its values.",
        "field.duplicate" => "Adds a copy of a field's kind, options and formula after it, titled with \"copy\", without values; answers the copy.",
        "field.move" => "Moves fields of a table before another field, or to the end; the columns of every view follow.",
        "tableView.add" => {
            "Creates a view of a table with its filter (each condition with an operator its field's kind takes and a value that is not blank), sorts, groups and column settings; answers it with its id."
        }
        "tableView.set" => {
            "Changes a view's title, kind, filter (each condition with an operator its field's kind takes and a value that is not blank, or as the view holds it already), sorts, groups, row height, frozen columns or columns' settings; members not given stay."
        }
        "tableView.delete" => "Deletes a view; the records stay.",
        "record.add" => "Adds records to a table, at the end or before another record; answers their ids.",
        "record.set" => "Changes values of records, each by its id, as one step; values not given stay.",
        "record.delete" => "Deletes records and their links, as one step.",
        "record.move" => "Moves records of a table before another record, or to the end.",
        "record.duplicate" => "Adds copies of records with their values, at the end or before another record; answers the copies' ids.",
        "record.history" => {
            "Reads a record's changes, newest first: its creation and each value changed, with the values before and after, who and when."
        }
        "file.read" => "Reads the records of a table (in order) or of a view (those its filter keeps, in its order), whole, a page at a time.",
        "file.import" => {
            "Brings a CSV, TSV or workbook file into the document: without `table`, as a new table made from its columns (a column of codes a number would change, such as `00123`, `+8613800138000` or a 19-digit card number, is text); with `table` and `writeMode: append` (the default), its rows are added after the table's records, and the table's fields and records stay (a column no field has the title of becomes a new field); with `writeMode: replace`, the table's records are deleted first, and only a table still in the starter shape (Title, Status, Notes) takes the file's columns as its fields."
        }
        "attachment.add" => "Stores a file's bytes in the document; answers the value to put in an attachment field's list.",
        "attachment.get" => "Reads an attachment's bytes (base64), name and type.",
        "dashboard.add" => "Creates a dashboard of widgets that count a table's records; answers it with its id.",
        "dashboard.set" => "Changes a dashboard's title, source table, widgets or layout; members not given stay.",
        "dashboard.delete" => "Deletes a dashboard; the tables stay.",
        _ => return None,
    })
}

/// What a command's parameters name, for the guard (`KitCommand::object_types`).
pub fn object_types(command: &str) -> &'static [(&'static str, &'static [&'static str])] {
    const TABLE: &[&str] = &["Table"];
    const FIELD: &[&str] = &["Field"];
    const VIEW: &[&str] = &["View"];
    const RECORD: &[&str] = &["Record"];
    const DASHBOARD: &[&str] = &["Dashboard"];
    // A record's values are keyed by field id and a link's records are ids in a value: the kit
    // declares what a call rests on of those (`under`), and a call naming one no longer here
    // rests on every object it names.
    match command {
        "table.add" => &[("fields[].options.targetTable", TABLE)],
        "table.set" => &[("id", TABLE), ("primaryField", FIELD)],
        "table.delete" => &[("id", TABLE)],
        "field.add" => &[
            ("table", TABLE),
            ("before", FIELD),
            ("options.targetTable", TABLE),
            ("options.symmetricField", FIELD),
            ("options.linkField", FIELD),
            ("options.targetField", FIELD),
            ("options.aiConfig.sourceField", FIELD),
        ],
        "field.set" => &[
            ("id", FIELD),
            ("options.targetTable", TABLE),
            ("options.symmetricField", FIELD),
            ("options.linkField", FIELD),
            ("options.targetField", FIELD),
            ("options.aiConfig.sourceField", FIELD),
        ],
        "field.delete" | "field.duplicate" => &[("id", FIELD)],
        "field.move" => &[("ids", FIELD), ("before", FIELD)],
        "tableView.add" => &[
            ("table", TABLE),
            ("sorts[].field", FIELD),
            ("groups[].field", FIELD),
            ("columns[].field", FIELD),
            ("filter.children[].field", FIELD),
            ("filter.children[].children[].field", FIELD),
            ("filter.children[].children[].children[].field", FIELD),
        ],
        "tableView.set" => &[
            ("id", VIEW),
            ("sorts[].field", FIELD),
            ("groups[].field", FIELD),
            ("columns[].field", FIELD),
            ("filter.children[].field", FIELD),
            ("filter.children[].children[].field", FIELD),
            ("filter.children[].children[].children[].field", FIELD),
        ],
        "tableView.delete" => &[("id", VIEW)],
        "record.add" => &[("table", TABLE), ("before", RECORD)],
        "record.set" => &[("records[].id", RECORD)],
        "record.delete" => &[("ids", RECORD)],
        "record.move" | "record.duplicate" => &[("ids", RECORD), ("before", RECORD)],
        "record.history" => &[("id", RECORD)],
        "file.read" => &[("table", TABLE), ("view", VIEW)],
        "file.import" => &[("table", TABLE)],
        "attachment.add" => &[("table", TABLE)],
        "dashboard.add" => &[
            ("sourceTable", TABLE),
            ("widgets[].query.field", FIELD),
            ("widgets[].query.groupByField", FIELD),
            ("widgets[].query.filters[].field", FIELD),
            ("widgets[].query.columns", FIELD),
        ],
        "dashboard.set" => &[
            ("id", DASHBOARD),
            ("sourceTable", TABLE),
            ("widgets[].query.field", FIELD),
            ("widgets[].query.groupByField", FIELD),
            ("widgets[].query.filters[].field", FIELD),
            ("widgets[].query.columns", FIELD),
        ],
        "dashboard.delete" => &[("id", DASHBOARD)],
        _ => &[],
    }
}

/// `body` (an engine request an agent's command makes) with every object its parameters name by
/// the editor's integer named by its stable id instead, as the agent named it: what the request
/// rests on is that object wherever it is, never a place in a list. Record values stay as they are.
pub fn stable(file: &TableFile, body: &Value) -> Value {
    match body {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let value = match crate::params::kind(key).and_then(|types| types.first()) {
                        Some(ty) if key != "before" && key != "after" => match value {
                            Value::Array(items) => Value::Array(items.iter().map(|item| stable_id(file, ty, item)).collect()),
                            other => stable_id(file, ty, other),
                        },
                        _ if key == "values" => value.clone(),
                        _ => stable(file, value),
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| stable(file, item)).collect()),
        other => other.clone(),
    }
}

fn stable_id(file: &TableFile, ty: &str, value: &Value) -> Value {
    if value.as_i64().is_none() {
        return value.clone();
    }
    crate::address::tool(file, ty, value).as_str().map_or_else(|| value.clone(), |id| json!(id))
}

/// The parameters of `command` that name objects ([`object_types`]'s paths).
pub fn objects(command: &str) -> &'static [&'static str] {
    static OBJECTS: OnceLock<std::collections::HashMap<&'static str, &'static [&'static str]>> = OnceLock::new();
    OBJECTS
        .get_or_init(|| {
            COMMANDS
                .iter()
                .map(|command| (*command, &*Box::leak(object_types(command).iter().map(|(path, _)| *path).collect::<Vec<_>>().into_boxed_slice())))
                .collect()
        })
        .get(command)
        .copied()
        .unwrap_or_default()
}

fn obj(params: &Value) -> &Map<String, Value> {
    static EMPTY: OnceLock<Map<String, Value>> = OnceLock::new();
    params.as_object().unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}

fn required<'v>(params: &'v Value, key: &str) -> Result<&'v Value, String> {
    params.get(key).ok_or_else(|| format!("`{key}` is missing"))
}

/// Typed ids of `kind` in `params[key]` (a list), as the editor's integers, every one of the
/// same table; answers the table too.
fn ids_of(file: &TableFile, kind: Kind, params: &Value, key: &str) -> Result<(i64, Vec<i64>), String> {
    let items = required(params, key)?.as_array().ok_or_else(|| format!("`{key}` is a list of ids (`{}:…`)", kind.word()))?;
    if items.is_empty() {
        return Err(format!("`{key}` is empty: name at least one {}", kind.word()));
    }
    let mut table = None;
    let mut locals = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let at = format!("{key}[{index}]");
        let id = local(file, kind, item, &at)?;
        let of = owner(file, kind, id).ok_or_else(|| format!("`{at}`: the {} has no table", kind.word()))?;
        if table.is_some_and(|table| table != of) {
            return Err(format!("`{key}` names {}s of two tables: one step acts in one table", kind.word()));
        }
        table = Some(of);
        if locals.contains(&id) {
            return Err(format!("`{at}` names {item} twice"));
        }
        locals.push(id);
    }
    Ok((table.unwrap_or_default(), locals))
}

/// A record's values as the engine takes them: keyed by the field's name, a link's records by
/// row key. `adding` refuses `null` (a new record's value left out is empty).
fn values_in(file: &TableFile, table: i64, values: &Value, at: &str, adding: bool) -> Result<Value, String> {
    let map = values.as_object().ok_or_else(|| format!("`{at}` is {values}: values keyed by the field's id, `{{\"field:…\": value}}`"))?;
    let fields = file.list_fields(table).map_err(|error| error.to_string())?;
    let mut out = Map::new();
    for (key, value) in map {
        let here = format!("{at}.{key}");
        let id = local(file, Kind::Field, &json!(key), &here)?;
        let field = fields.iter().find(|field| field.id == id).ok_or_else(|| format!("`{here}`: the field is not one of the record's table"))?;
        if value.is_null() && adding {
            return Err(format!("`{here}` is null: a new record's value left out is empty; leave the field out"));
        }
        let value = if field.field_type == "linkToRecord" && !value.is_null() {
            let items = value
                .as_array()
                .ok_or_else(|| format!("`{here}` is {value}: a link's value is a list of record ids (`[\"record:…\"]`; `[]` unlinks)"))?;
            Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        // A linked record is a live one.
                        let at = format!("{here}[{index}]");
                        local(file, Kind::Record, item, &at)?;
                        bare(Kind::Record, item, &at).map(|key| json!(key))
                    })
                    .collect::<Result<_, _>>()?,
            )
        } else {
            value.clone()
        };
        out.insert(field.name.clone(), value);
    }
    Ok(Value::Object(out))
}

/// Field options as the engine takes them (the agent's [`options_schema`]).
fn options_in(file: &TableFile, options: &Value) -> Result<Value, String> {
    let Some(map) = options.as_object() else { return Err(format!("`options` is {options}: an object of the kind's settings")) };
    let listed = obj(&options_schema()["properties"]).clone();
    let mut out = Map::new();
    for (key, value) in map {
        let at = format!("options.{key}");
        if !listed.contains_key(key) {
            return Err(format!(
                "`{at}` is not a field option: the options are {}",
                listed.keys().map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ")
            ));
        }
        let value = match key.as_str() {
            "choices" => {
                let items = value.as_array().ok_or_else(|| format!("`{at}` is a list of `{{name, color?}}`"))?;
                for (index, item) in items.iter().enumerate() {
                    let choice = item
                        .as_object()
                        .ok_or_else(|| format!("`{at}[{index}]` is {item}: a choice is `{{\"name\": \"Open\"}}`, with `color` if it has one"))?;
                    if let Some(other) = choice.keys().find(|key| !matches!(key.as_str(), "name" | "color")) {
                        return Err(format!("`{at}[{index}]` has `{other}`: a choice is `{{name, color?}}`"));
                    }
                    if !choice.get("name").is_some_and(Value::is_string) {
                        return Err(format!("`{at}[{index}].name` is the choice's value, a text"));
                    }
                }
                value.clone()
            }
            "aggregation" => {
                json!(query_words::parse_aggregation(value, &at, &query_words::AGGREGATIONS)?)
            }
            "action" => {
                const FORM: &str = "`{\"kind\": \"openUrl\", \"url\": \"https://…\"}` or `{\"kind\": \"runWorkflow\", \"workflowId\": 12}`";
                let action = value.as_object().ok_or_else(|| format!("`{at}` is {value}: a button's action is {FORM}"))?;
                let wanted = match action.get("kind").and_then(Value::as_str) {
                    Some("openUrl") => ("url", Value::is_string as fn(&Value) -> bool),
                    Some("runWorkflow") => ("workflowId", Value::is_i64 as fn(&Value) -> bool),
                    _ => return Err(format!("`{at}.kind` is {}: a button's action is {FORM}", action.get("kind").unwrap_or(&Value::Null))),
                };
                if let Some(other) = action.keys().find(|key| *key != "kind" && *key != wanted.0) {
                    return Err(format!("`{at}.{other}` is not taken: a button's action is {FORM}"));
                }
                if !action.get(wanted.0).is_some_and(wanted.1) {
                    return Err(format!("`{at}.{}` is {}: a button's action is {FORM}", wanted.0, action.get(wanted.0).unwrap_or(&Value::Null)));
                }
                value.clone()
            }
            "aiConfig" => {
                let mut config = value.as_object().cloned().ok_or_else(|| format!("`{at}` is an object"))?;
                if let Some(source) = config.get("sourceField").cloned() {
                    config.insert("sourceField".into(), json!(local(file, Kind::Field, &source, &format!("{at}.sourceField"))?));
                }
                if config.contains_key("sourceFieldName") {
                    return Err(format!("`{at}.sourceFieldName` is not taken: name the field by its id in `sourceField`"));
                }
                // The ranges the declaration states and the model run reads (a count past them
                // would be cut to them when the model runs, not refused).
                // Shapes and resolutions are written as they are shown (`16:9`, `2K`), so the
                // declaration names them in words and the check is here.
                for (member, words) in [("aspectRatio", &kition_table_ai::ASPECT_RATIOS[..]), ("resolution", &kition_table_ai::RESOLUTIONS[..])] {
                    if let Some(given) = config.get(member)
                        && !given.as_str().is_some_and(|word| words.contains(&word))
                    {
                        return Err(format!("`{at}.{member}` is {given}: one of {}", words.join(", ")));
                    }
                }
                for (member, most) in [("n", Some(kition_table_ai::MAX_IMAGE_COUNT)), ("maxWords", None)] {
                    if let Some(given) = config.get(member)
                        && !given.as_i64().is_some_and(|count| count >= 1 && most.is_none_or(|most| count <= most))
                    {
                        let range = most.map_or_else(|| "from 1".to_owned(), |most| format!("from 1 to {most}"));
                        return Err(format!("`{at}.{member}` is {given}: a whole number {range}"));
                    }
                }
                Value::Object(config)
            }
            other => match OPTION_IDS.iter().find(|(name, _)| *name == other) {
                Some((_, kind)) => json!(local(file, *kind, value, &at)?),
                None => value.clone(),
            },
        };
        out.insert(key.clone(), value);
    }
    Ok(Value::Object(out))
}

/// The members of a new or changed field, as the engine's request takes them.
fn field_body(file: &TableFile, params: &Value, out: &mut Map<String, Value>) -> Result<(), String> {
    for key in ["title", "name", "kind", "required", "readonly", "formula"] {
        if let Some(value) = params.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(options) = params.get("options") {
        out.insert("options".into(), options_in(file, options)?);
    }
    Ok(())
}

/// The table, view and field ids `id` names.
fn field_of(file: &TableFile, value: &Value, at: &str) -> Result<(i64, i64), String> {
    let field = local(file, Kind::Field, value, at)?;
    Ok((owner(file, Kind::Field, field).ok_or("the field has no table")?, field))
}

fn view_of(file: &TableFile, value: &Value, at: &str) -> Result<(i64, i64), String> {
    let view = local(file, Kind::View, value, at)?;
    Ok((owner(file, Kind::View, view).ok_or("the view has no table")?, view))
}

/// The fields the conditions of an agent's `filter` name, by the ids the file stores them under.
pub(crate) fn filter_fields(file: &TableFile, filter: &Value) -> BTreeSet<String> {
    let children = filter["children"].as_array().into_iter().flatten();
    children
        .flat_map(|child| {
            let field = local(file, Kind::Field, &child["field"], "field").ok();
            let mut fields = filter_fields(file, child);
            fields.extend(field.and_then(|field| crate::place::resolve(file, "Field", &json!(field))));
            fields
        })
        .collect()
}

/// Refuses a condition a view would leave out, showing the records it was to hide: one with an
/// operator a field of type `kind` does not take, or with a blank value where it needs one.
fn counts(kind: &str, operator: &str, value: &Value, at: &str) -> Result<(), String> {
    let offered = editor_operators(kind);
    if !offered.is_empty() && !offered.contains(&operator) {
        return Err(format!("`{at}.operator` is `{operator}`: a {kind} field is filtered with `{}`", offered.join("`, `")));
    }
    if active(kind, operator, value) {
        Ok(())
    } else {
        Err(format!("`{at}.value` is {value}, which is blank: `{operator}` compares the field with a value"))
    }
}

/// A view's settings as the engine's requests set them, for the view `view` of table `table` (0:
/// one that is not there yet).
fn settings_calls(file: &TableFile, table: i64, view: i64, params: &Value) -> Result<Vec<(String, Value)>, String> {
    let base = json!({ "tableId": table, "viewId": view });
    let fields = file.list_fields(table).map_err(|error| error.to_string())?;
    let field_of_table = |value: &str, at: &str| -> Result<i64, String> {
        let id = local(file, Kind::Field, &json!(value), at)?;
        if fields.iter().any(|field| field.id == id) { Ok(id) } else { Err(format!("`{at}` names a field of another table")) }
    };
    let mut calls = Vec::new();
    if let Some(filter) = params.get("filter") {
        // The conditions the view holds are taken as they were read: one can have been left out of
        // the view since, by a change of its field's kind, or still wait for its value.
        let held = if view == 0 { None } else { crate::agent_read::filter_of(file, view)? };
        let held: Vec<Value> = held.iter().flat_map(query_words::conditions).map(query_words::condition_json).collect();
        let group = query_words::parse_group_keeping(filter, "filter", &held)?;
        fn tree(group: &Group, at: &str, condition: &dyn Fn(&Condition, &str) -> Result<Value, String>) -> Result<Value, String> {
            let children = group
                .children
                .iter()
                .enumerate()
                .map(|(index, child)| {
                    let at = format!("{at}.children[{index}]");
                    Ok(match child {
                        Node::Group(group) => json!({ "group": tree(group, &at, condition)? }),
                        Node::Condition(child) => json!({ "condition": condition(child, &at)? }),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(json!({ "conjunction": group.conjunction, "children": children }))
        }
        let condition = |condition: &Condition, at: &str| -> Result<Value, String> {
            let id = field_of_table(&condition.field, &format!("{at}.field"))?;
            let value = condition.value.clone().unwrap_or(Value::Null);
            if !held.contains(&query_words::condition_json(condition)) {
                let kind = fields.iter().find(|field| field.id == id).map_or("", |field| field.field_type.as_str());
                counts(kind, &condition.operator, &value, at)?;
            }
            Ok(json!({ "fieldId": id, "operator": condition.operator, "value": value }))
        };
        let mut call = base.clone();
        call["tree"] = if group.children.is_empty() { Value::Null } else { tree(&group, "filter", &condition)? };
        calls.push(("tableView.setFilterTree".to_owned(), call));
    }
    for (key, method) in [("sorts", "tableView.setSorts"), ("groups", "tableView.setGroups")] {
        if let Some(value) = params.get(key) {
            let items = query_words::parse_sorts(value, key)?
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    Ok(json!({ "fieldId": field_of_table(&item.field, &format!("{key}[{index}].field"))?, "direction": item.direction }))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let mut call = base.clone();
            call["items"] = Value::Array(items);
            calls.push((method.to_owned(), call));
        }
    }
    let mut config = base.clone();
    if let Some(height) = params.get("rowHeight") {
        if !height.as_str().is_some_and(|height| ROW_HEIGHTS.contains(&height)) {
            return Err(format!("`rowHeight` is {height}: one of `short`, `medium`, `tall`, `extraTall`"));
        }
        config["rowHeight"] = height.clone();
    }
    if let Some(count) = params.get("frozenColumnCount") {
        if !count.as_u64().is_some_and(|count| count <= fields.len() as u64) {
            return Err(format!("`frozenColumnCount` is {count}: a whole number from 0 to the table's {} columns", fields.len()));
        }
        config["frozenColumnCount"] = count.clone();
    }
    if config.as_object().is_some_and(|config| config.len() > 2) {
        calls.push(("tableView.setConfig".to_owned(), config));
    }
    if let Some(columns) = params.get("columns") {
        let items = columns.as_array().ok_or("`columns` is a list of `{field, hidden?, width?}`")?;
        let mut seen = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let at = format!("columns[{index}]");
            let column = item.as_object().ok_or_else(|| format!("`{at}` is {item}: a column is `{{field, hidden?, width?}}`"))?;
            if let Some(other) = column.keys().find(|key| !matches!(key.as_str(), "field" | "hidden" | "width")) {
                return Err(format!("`{at}` has `{other}`: a column is `{{field, hidden?, width?}}`"));
            }
            let field = column.get("field").and_then(Value::as_str).ok_or_else(|| format!("`{at}.field` names the column's field by its id"))?;
            let field = field_of_table(field, &format!("{at}.field"))?;
            if seen.contains(&field) {
                return Err(format!("`{at}` names a column listed before it"));
            }
            seen.push(field);
            let hidden = match column.get("hidden") {
                None => false,
                Some(Value::Bool(hidden)) => *hidden,
                Some(other) => return Err(format!("`{at}.hidden` is {other}: true or false")),
            };
            let width = match column.get("width") {
                None => kition_table_file::DEFAULT_COLUMN_WIDTH,
                Some(value) => value
                    .as_i64()
                    .filter(|width| (40..=1200).contains(width))
                    .ok_or_else(|| format!("`{at}.width` is {value}: a whole number of pixels from 40 to 1200"))?,
            };
            let mut call = base.clone();
            call["fieldId"] = json!(field);
            call["hidden"] = json!(hidden);
            call["width"] = json!(width);
            calls.push(("tableView.setField".to_owned(), call));
        }
    }
    Ok(calls)
}

/// A dashboard as the engine's `dashboard.set` takes it, from the agent's form; `current` is the
/// dashboard as the agent reads it now (members not given stay).
fn dashboard_body(file: &TableFile, key: &str, params: &Value, current: Option<Value>) -> Result<Value, String> {
    let mut merged = current.unwrap_or_else(|| json!({ "layout": [], "widgets": [] }));
    for member in ["title", "sourceTable", "widgets", "layout"] {
        if let Some(value) = params.get(member) {
            merged[member] = value.clone();
        }
    }
    let source = match merged.get("sourceTable") {
        Some(value) if !value.is_null() => Some(local(file, Kind::Table, value, "sourceTable")?),
        _ => None,
    };
    let fields = source.map(|table| file.list_fields(table)).transpose().map_err(|error| error.to_string())?.unwrap_or_default();
    let name = |value: &Value, at: &str| -> Result<Value, String> {
        let id = local(file, Kind::Field, value, at)?;
        fields
            .iter()
            .find(|field| field.id == id)
            .map(|field| json!(field.name))
            .ok_or_else(|| format!("`{at}` names a field that is not one of the sourceTable's"))
    };
    let mut widgets = Vec::new();
    for (index, widget) in merged["widgets"].as_array().into_iter().flatten().enumerate() {
        let at = format!("widgets[{index}]");
        let mut out = widget.as_object().cloned().ok_or_else(|| format!("`{at}` is a widget object"))?;
        let id = bare(Kind::Widget, out.get("id").unwrap_or(&Value::Null), &format!("{at}.id"))?.to_owned();
        out.insert("id".into(), json!(id));
        if let Some(query) = out.get("query").cloned() {
            let mut query = query.as_object().cloned().ok_or_else(|| format!("`{at}.query` is an object"))?;
            for (kept, stored) in [("field", "fieldName"), ("groupByField", "groupByFieldName")] {
                if let Some(value) = query.remove(kept) {
                    query.insert(stored.into(), name(&value, &format!("{at}.query.{kept}"))?);
                }
            }
            if let Some(Value::Array(filters)) = query.get_mut("filters") {
                for (at_filter, filter) in filters.iter_mut().enumerate() {
                    if let Some(filter) = filter.as_object_mut()
                        && let Some(value) = filter.remove("field")
                    {
                        filter.insert("fieldName".into(), name(&value, &format!("{at}.query.filters[{at_filter}].field"))?);
                    }
                }
            }
            if let Some(Value::Array(columns)) = query.get_mut("columns") {
                for (at_column, column) in columns.iter_mut().enumerate() {
                    *column = name(column, &format!("{at}.query.columns[{at_column}]"))?;
                }
            }
            out.insert("query".into(), Value::Object(query));
        }
        widgets.push(Value::Object(out));
    }
    let layout = merged["layout"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, item)| {
            let mut item = item.clone();
            let key = bare(Kind::Widget, item.get("widgetId").unwrap_or(&Value::Null), &format!("layout[{index}].widgetId"))?.to_owned();
            item["widgetId"] = json!(key);
            Ok(item)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut body = json!({ "dashboardId": key, "title": merged.get("title").cloned().unwrap_or(json!("")), "widgets": widgets, "layout": layout });
    if let Some(table) = source {
        body["sourceTable"] = json!(table);
    }
    Ok(body)
}

/// Where a record or field goes before `before`, refusing one of another table.
fn before_in(file: &TableFile, kind: Kind, table: i64, params: &Value) -> Result<Option<i64>, String> {
    let Some(value) = params.get("before") else { return Ok(None) };
    let id = local(file, kind, value, "before")?;
    if owner(file, kind, id) != Some(table) {
        return Err(format!("`before` names a {} of another table", kind.word()));
    }
    Ok(Some(id))
}

/// The index `ids` (a table's fields) go to so they come before `before` (or at the end).
fn field_index(file: &TableFile, table: i64, moving: &[i64], before: Option<i64>) -> Result<usize, String> {
    let fields: Vec<i64> =
        file.list_fields(table).map_err(|error| error.to_string())?.into_iter().map(|field| field.id).filter(|id| !moving.contains(id)).collect();
    Ok(match before {
        Some(before) => fields.iter().position(|id| *id == before).ok_or("`before` is one of the fields moved: name a field that stays")?,
        None => fields.len(),
    })
}

fn row_key(file: &TableFile, record: i64) -> String {
    file.tool_id(ObjectKind::Record, record).unwrap_or_default()
}

/// The engine's requests an agent's command makes, in order, as far as they are known before it
/// runs: what its premises rest on (`under`), and the whole command for those that make one
/// request. A command that reads makes none.
/// An undo or redo request's scope, as the host gave it.
fn scoped(params: &Value) -> Value {
    params.get("scope").map_or_else(|| json!({}), |scope| json!({ "scope": scope }))
}

pub fn calls(file: &TableFile, command: &str, params: &Value) -> Result<Vec<(String, Value)>, String> {
    let one = |method: &str, body: Value| Ok(vec![(method.to_owned(), body)]);
    match command {
        "edit.undo" => one("history.undo", scoped(params)),
        "edit.redo" => one("history.redo", scoped(params)),
        "table.add" => {
            let mut body = Map::new();
            for key in ["title", "name", "description"] {
                if let Some(value) = params.get(key) {
                    body.insert(key.into(), value.clone());
                }
            }
            if let Some(fields) = params.get("fields") {
                let items = fields.as_array().ok_or("`fields` is a list of fields")?;
                let mut out = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let mut field = Map::new();
                    field_body(file, item, &mut field).map_err(|error| error.replacen('`', &format!("`fields[{index}]."), 1))?;
                    if index == 0 {
                        field.insert("primary".into(), json!(true));
                    }
                    out.push(Value::Object(field));
                }
                body.insert("fields".into(), Value::Array(out));
            }
            if let Some(views) = params.get("views") {
                body.insert("views".into(), views.clone());
            }
            one("table.add", Value::Object(body))
        }
        "table.set" => {
            let mut body = json!({ "tableId": local(file, Kind::Table, required(params, "id")?, "id")? });
            for key in ["title", "description"] {
                if let Some(value) = params.get(key) {
                    body[key] = value.clone();
                }
            }
            if let Some(field) = params.get("primaryField") {
                let (table, field) = field_of(file, field, "primaryField")?;
                if json!(table) != body["tableId"] {
                    return Err("`primaryField` names a field of another table".into());
                }
                body["primaryField"] = json!(field);
            }
            one("table.set", body)
        }
        "table.delete" => one("table.delete", json!({ "tableId": local(file, Kind::Table, required(params, "id")?, "id")? })),
        "field.add" => {
            let table = local(file, Kind::Table, required(params, "table")?, "table")?;
            let mut body = Map::new();
            body.insert("tableId".into(), json!(table));
            field_body(file, params, &mut body)?;
            // Before a field: at its place among the table's fields, counted from 1.
            if let Some(before) = before_in(file, Kind::Field, table, params)? {
                body.insert("order".into(), json!(field_index(file, table, &[], Some(before))? + 1));
            }
            one("field.add", Value::Object(body))
        }
        "field.set" => {
            let (table, field) = field_of(file, required(params, "id")?, "id")?;
            let mut body = Map::new();
            body.insert("tableId".into(), json!(table));
            body.insert("fieldId".into(), json!(field));
            field_body(file, params, &mut body)?;
            one("field.set", Value::Object(body))
        }
        "field.delete" | "field.duplicate" => {
            let (table, field) = field_of(file, required(params, "id")?, "id")?;
            one(command, json!({ "tableId": table, "fieldId": field }))
        }
        "field.move" => {
            let (table, fields) = ids_of(file, Kind::Field, params, "ids")?;
            let before = before_in(file, Kind::Field, table, params)?;
            let index = field_index(file, table, &fields, before)?;
            one("edit.transact", json!({ "ops": [{ "op": "fields.move", "tableId": table, "fieldIds": fields, "toIndex": index }] }))
        }
        "tableView.add" => {
            let table = local(file, Kind::Table, required(params, "table")?, "table")?;
            let mut body = json!({ "tableId": table, "title": required(params, "title")? });
            if let Some(kind) = params.get("kind") {
                body["kind"] = kind.clone();
            }
            // The settings name fields by id: each must name one of the table's live fields now,
            // as for tableView.set (the view they go to is made when the command runs).
            settings_calls(file, table, 0, params)?;
            one("tableView.add", body)
        }
        "tableView.set" => {
            let (table, view) = view_of(file, required(params, "id")?, "id")?;
            let mut calls = Vec::new();
            let mut body = json!({ "tableId": table, "viewId": view });
            for key in ["title", "kind"] {
                if let Some(value) = params.get(key) {
                    body[key] = value.clone();
                }
            }
            if body.as_object().is_some_and(|body| body.len() > 2) {
                calls.push(("tableView.set".to_owned(), body));
            }
            calls.extend(settings_calls(file, table, view, params)?);
            Ok(calls)
        }
        "tableView.delete" => {
            let (table, view) = view_of(file, required(params, "id")?, "id")?;
            one("tableView.delete", json!({ "tableId": table, "viewId": view }))
        }
        "record.add" => {
            let table = local(file, Kind::Table, required(params, "table")?, "table")?;
            before_in(file, Kind::Record, table, params)?;
            let items = required(params, "records")?.as_array().ok_or("`records` is a list of `{values}`")?;
            if items.is_empty() {
                return Err("`records` is empty: give at least one `{values}`".into());
            }
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let at = format!("records[{index}]");
                    let record = item.as_object().ok_or_else(|| format!("`{at}` is {item}: a new record is `{{\"values\": {{…}}}}`"))?;
                    if let Some(other) = record.keys().find(|key| key.as_str() != "values") {
                        return Err(format!("`{at}` has `{other}`: a new record is `{{values}}`; the answer gives its id"));
                    }
                    let values = values_in(file, table, required(item, "values")?, &format!("{at}.values"), true)?;
                    Ok(("record.add".to_owned(), json!({ "tableId": table, "values": values })))
                })
                .collect()
        }
        "record.set" => {
            let items = required(params, "records")?.as_array().ok_or("`records` is a list of `{id, values}`")?;
            if items.is_empty() {
                return Err("`records` is empty: give at least one `{id, values}`".into());
            }
            let mut seen = Vec::new();
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let at = format!("records[{index}]");
                    let record = item.as_object().ok_or_else(|| format!("`{at}` is {item}: a record is `{{id, values}}` as file.read reads it"))?;
                    if let Some(other) = record.keys().find(|key| !matches!(key.as_str(), "id" | "values")) {
                        return Err(format!("`{at}` has `{other}`: a record is `{{id, values}}`"));
                    }
                    let id = local(file, Kind::Record, required(item, "id")?, &format!("{at}.id"))?;
                    if seen.contains(&id) {
                        return Err(format!("`{at}.id` names a record given before it: give each record once"));
                    }
                    seen.push(id);
                    let table = owner(file, Kind::Record, id).ok_or("the record has no table")?;
                    let values = values_in(file, table, required(item, "values")?, &format!("{at}.values"), false)?;
                    Ok(("record.set".to_owned(), json!({ "tableId": table, "recordId": id, "values": values })))
                })
                .collect()
        }
        "record.delete" => {
            let (table, records) = ids_of(file, Kind::Record, params, "ids")?;
            Ok(records.into_iter().map(|record| ("record.delete".to_owned(), json!({ "tableId": table, "recordId": record }))).collect())
        }
        "record.move" => {
            let (table, records) = ids_of(file, Kind::Record, params, "ids")?;
            let before = before_in(file, Kind::Record, table, params)?;
            if before.is_some_and(|before| records.contains(&before)) {
                return Err("`before` is one of the records moved: name a record that stays".into());
            }
            let keys: Vec<String> = records.iter().map(|record| row_key(file, *record)).collect();
            let before = before.map(|before| json!(row_key(file, before))).unwrap_or(Value::Null);
            one("edit.transact", json!({ "ops": [{ "op": "records.move", "tableId": table, "rowKeys": keys, "before": before }] }))
        }
        "record.duplicate" => {
            let (table, records) = ids_of(file, Kind::Record, params, "ids")?;
            let before = before_in(file, Kind::Record, table, params)?;
            let position = match before {
                Some(before) => file.get_record(table, before).map_err(|error| error.to_string())?.order,
                None => 0,
            };
            let keys: Vec<String> = records.iter().map(|record| row_key(file, *record)).collect();
            one("record.bulkCopy", json!({ "tableId": table, "rowKeys": keys, "targetPosition": position }))
        }
        "dashboard.add" => one("dashboard.set", dashboard_body(file, "new", params, None)?),
        "dashboard.set" => {
            let key = bare(Kind::Dashboard, required(params, "id")?, "id")?.to_owned();
            let current = file.list_dashboards().map_err(|error| error.to_string())?.into_iter().find(|dashboard| dashboard.id == key);
            let current = current.ok_or_else(|| format!("`id`: no dashboard has the id {}; table_inspect lists the ids", params["id"]))?;
            one("dashboard.set", dashboard_body(file, &key, params, Some(dashboard_json(file, &current)))?)
        }
        "dashboard.delete" => {
            let key = bare(Kind::Dashboard, required(params, "id")?, "id")?.to_owned();
            if !file.list_dashboards().map_err(|error| error.to_string())?.iter().any(|dashboard| dashboard.id == key) {
                return Err(format!("`id`: no dashboard has the id {}; table_inspect lists the ids", params["id"]));
            }
            one("dashboard.delete", json!({ "dashboardId": key }))
        }
        "attachment.add" => {
            let table = local(file, Kind::Table, required(params, "table")?, "table")?;
            let mut body = json!({ "tableId": table });
            for key in ["name", "mimeType", "data"] {
                body[key] = required(params, key)?.clone();
            }
            one("attachment.add", body)
        }
        _ => Ok(Vec::new()),
    }
}

/// Refuses an agent the person's undo history: `edit.undo` and `edit.redo` with `scope: "person"`.
/// The host's own `scope: "agent"` goes through.
fn refuse_person_scope(command: &str, params: &Value) -> Result<(), String> {
    if params["scope"] == "person" {
        return Err(format!("`scope` \"person\" of `{command}` is the person's, not an agent's: give {command} without `scope`, for your own steps"));
    }
    Ok(())
}

/// Why an agent's `attachment.add` is refused in the open editor. A person's file goes to the
/// host's store there (`web/src/assets.ts`), and the engine reaches no host: holding the bytes in
/// the session instead is for a headless run alone (kition-sdk `docs/standards/kit-assets.md` K4).
const NO_ATTACHMENT_STORE: &str = "Files cannot be added here: the table is open in its editor, where an agent's step does not reach the app's attachments. Ask the person to add the file to the cell";

impl TableDocument {
    /// Runs an agent's command ([`COMMANDS`]) on the engine's requests and answers what it read or
    /// made, in the agent's form. A command that makes several requests is one undo step, and a
    /// failed one leaves the document as it was.
    pub(crate) fn run_agent(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        if !params.is_object() {
            return Err(format!("the params of `{command}` are an object"));
        }
        match command {
            "file.read" => return crate::agent_read::read(&self.file, params),
            "record.history" => return self.agent_history(params),
            "attachment.get" => return self.dispatch("attachment.get", params),
            // No host gate: the call runs in the open editor.
            "attachment.add" if self.for_agent() && kition_kit::dispatch::role().is_none() => return Err(NO_ATTACHMENT_STORE.into()),
            // The edit history's own bookkeeping (what is saved) follows the step taken back.
            "edit.undo" | "edit.redo" => {
                if self.for_agent() {
                    refuse_person_scope(command, params)?;
                }
                let method = if command == "edit.undo" { "history.undo" } else { "history.redo" };
                let answer = self.call(method, &scoped(params))?;
                return Ok(json!({ "done": answer["result"]["done"] }));
            }
            "file.import" => {
                let request = crate::common::import_request(&self.file, params, self.doc.document_id)?;
                let answer = self.call("file.runImport", &request)?;
                let result = &answer["result"];
                return Ok(json!({
                    "table": of_local(&self.file, Kind::Table, result["tableId"].as_i64().unwrap_or_default()),
                    "rowsCreated": result["rowsCreated"], "rowsUpdated": result["rowsUpdated"], "rowsSkipped": result["rowsSkipped"],
                    "fieldsCreated": result["fieldsCreated"], "warnings": result["warnings"],
                }));
            }
            _ => {}
        }
        let planned = calls(&self.file, command, params)?;
        let several = planned.len() > 1 || matches!(command, "record.add" | "tableView.add" | "dashboard.add");
        let command = command.to_owned();
        let params = params.clone();
        self.run_steps(several, move |doc| doc.agent_steps(&command, &params, planned))
    }

    fn agent_steps(&mut self, command: &str, params: &Value, planned: Vec<(String, Value)>) -> Result<Value, String> {
        match command {
            "edit.undo" | "edit.redo" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let answer = self.dispatch(&method, &body)?;
                Ok(json!({ "done": answer["done"] }))
            }
            "table.add" | "table.set" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let answer = self.dispatch(&method, &body)?;
                let table = self.file.get_table(answer["id"].as_i64().unwrap_or_default()).map_err(|error| error.to_string())?;
                table_json(&self.file, &table)
            }
            "field.add" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let table = body["tableId"].as_i64().unwrap_or_default();
                let answer = self.dispatch(&method, &body)?;
                self.field_answer(table, answer["id"].as_i64().unwrap_or_default())
            }
            "field.set" | "field.duplicate" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let table = body["tableId"].as_i64().unwrap_or_default();
                let answer = self.dispatch(&method, &body)?;
                self.field_answer(table, answer["id"].as_i64().unwrap_or_default())
            }
            "tableView.add" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let table = body["tableId"].as_i64().unwrap_or_default();
                let answer = self.dispatch(&method, &body)?;
                let view = answer["id"].as_i64().unwrap_or_default();
                for (method, body) in settings_calls(&self.file, table, view, params)? {
                    self.dispatch(&method, &body)?;
                }
                self.view_answer(table, view)
            }
            "tableView.set" => {
                let (table, view) = view_of(&self.file, &params["id"], "id")?;
                for (method, body) in planned {
                    self.dispatch(&method, &body)?;
                }
                self.view_answer(table, view)
            }
            "record.add" => {
                let table = local(&self.file, Kind::Table, &params["table"], "table")?;
                let mut keys = Vec::new();
                for (method, body) in planned {
                    let answer = self.dispatch(&method, &body)?;
                    keys.push(answer["rowKey"].as_str().unwrap_or_default().to_owned());
                }
                if let Some(before) = before_in(&self.file, Kind::Record, table, params)? {
                    let before = row_key(&self.file, before);
                    self.dispatch(
                        "edit.transact",
                        &json!({ "ops": [{ "op": "records.move", "tableId": table, "rowKeys": keys, "before": before }] }),
                    )?;
                }
                Ok(json!({ "ids": keys.iter().map(|key| typed(Kind::Record, key)).collect::<Vec<_>>() }))
            }
            "record.set" => {
                let mut ids = Vec::new();
                for (method, body) in planned {
                    let answer = self.dispatch(&method, &body)?;
                    ids.push(typed(Kind::Record, answer["rowKey"].as_str().unwrap_or_default()));
                }
                Ok(json!({ "ids": ids }))
            }
            "record.duplicate" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                let answer = self.dispatch(&method, &body)?;
                let ids: Vec<String> =
                    answer["newRowKeys"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|key| typed(Kind::Record, key)).collect();
                Ok(json!({ "ids": ids }))
            }
            "dashboard.add" | "dashboard.set" => {
                let (method, mut body) = planned.into_iter().next().ok_or("nothing to run")?;
                if command == "dashboard.add" {
                    body["dashboardId"] = json!(kition_table_file::ids::object().as_str());
                }
                let answer = self.dispatch(&method, &body)?;
                let key = answer["id"].as_str().unwrap_or_default().to_owned();
                let dashboard = self
                    .file
                    .list_dashboards()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .find(|dashboard| dashboard.id == key)
                    .ok_or("the dashboard is gone")?;
                Ok(dashboard_json(&self.file, &dashboard))
            }
            "attachment.add" => {
                let (method, body) = planned.into_iter().next().ok_or("nothing to run")?;
                self.dispatch(&method, &body)
            }
            _ => {
                for (method, body) in planned {
                    self.dispatch(&method, &body)?;
                }
                Ok(json!({}))
            }
        }
    }

    fn field_answer(&self, table: i64, field: i64) -> Result<Value, String> {
        let field = self.file.get_field(table, field).map_err(|error| error.to_string())?;
        Ok(field_json(&self.file, &field))
    }

    fn view_answer(&self, table: i64, view: i64) -> Result<Value, String> {
        let table = self.file.get_table(table).map_err(|error| error.to_string())?;
        let view = table.views.iter().find(|candidate| candidate.id == view).ok_or("the view is gone")?;
        view_json(&self.file, &table, view)
    }

    /// `record.history {id, limit?, cursor?}`: the record's changes, newest first, a page at a time, with the
    /// fields and values by the agent's ids.
    fn agent_history(&mut self, params: &Value) -> Result<Value, String> {
        let record = local(&self.file, Kind::Record, required(params, "id")?, "id")?;
        let table = owner(&self.file, Kind::Record, record).ok_or("the record has no table")?;
        let limit = match params.get("limit") {
            None => 50,
            Some(value) => {
                value.as_i64().filter(|limit| (1..=200).contains(limit)).ok_or_else(|| format!("`limit` is {value}: a whole number from 1 to 200"))?
            }
        };
        let offset = match params.get("cursor") {
            None => 0,
            Some(value) => value
                .as_str()
                .and_then(|cursor| cursor.parse::<i64>().ok())
                .ok_or_else(|| format!("`cursor` is {value}: the `next.params.cursor` of a previous answer, such as \"50\""))?,
        };
        let answer = self.dispatch("record.history", &json!({ "tableId": table, "recordId": record, "limit": limit, "offset": offset }))?;
        let fields = self.file.list_fields(table).map_err(|error| error.to_string())?;
        let by_name = |values: &Value| -> Value {
            match values.as_object() {
                Some(map) => Value::Object(
                    map.iter()
                        .filter_map(|(name, value)| {
                            let field = fields.iter().find(|field| field.name == *name)?;
                            Some((of_local(&self.file, Kind::Field, field.id).as_str()?.to_owned(), value.clone()))
                        })
                        .collect(),
                ),
                None => values.clone(),
            }
        };
        let mut entries: Vec<Value> = answer["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let mut entry = json!({ "action": item["action"], "actor": item["actor"], "createdAt": item["createdAt"] });
                let whole = item.get("fieldId").and_then(Value::as_i64).is_none();
                if let Some(field) = item.get("fieldId").and_then(Value::as_i64) {
                    entry["field"] = of_local(&self.file, Kind::Field, field);
                }
                for key in ["before", "after"] {
                    if let Some(value) = item.get(key) {
                        entry[key] = if whole { by_name(value) } else { value.clone() };
                    }
                }
                entry
            })
            .collect();
        let total = answer["total"].as_i64().unwrap_or_default();
        let next = |after: i64| json!({ "command": "record.history", "params": { "id": params["id"], "cursor": after.to_string() } });
        // No more than fit in what an agent is given of one step, so that `next` skips none.
        let rest = json!({ "entries": [], "total": total, "next": next(total) });
        entries.truncate(kition_kit::paging::fitting(&rest, &entries));
        let after = offset + i64::try_from(entries.len()).unwrap_or_default();
        let mut out = json!({ "entries": entries, "total": total });
        if after < total {
            out["next"] = next(after);
        }
        Ok(out)
    }
}

/// Every parameter of every agent command an agent may leave out or give, as `obj`, for tests.
pub fn members(command: &str) -> Vec<String> {
    input_schema(command).as_ref().map(obj).map(|params| params.keys().cloned().collect()).unwrap_or_default()
}
