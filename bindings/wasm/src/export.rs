//! `file.export`: one table as a CSV or Markdown file's bytes, base64, for the host to write
//! as a new file (Kit UI protocol `host/write` mode `export`, KHP A41). The editor's Export and the
//! agent's `table_export` (`kit.json` `agent.export`) run it; the engine writes no file and the
//! document does not change. It answers the file at the top level (`data`), not as a data-document
//! request's `{ result, change }`, because the host reads the file from the answer's `data`.
//! The editor names the table by its integer; an agent, and anyone through the headless kit, by
//! the id the reads answer (`table:…`, [`from_published`]).

use base64::Engine as _;
use kition_table_api::records;
use kition_table_file::{Table, TableFile};
use serde_json::{Value, json};

use crate::agent_ids::{self, Kind};
use crate::error;

/// The command id.
pub const EXPORT_COMMAND: &str = "file.export";

/// The formats it writes: extension and MIME type, as `kit.json` `exports` declares them.
pub const EXPORT_FORMATS: &[(&str, &str)] = &[("csv", "text/csv"), ("md", "text/markdown")];

/// Its parameters (a `ParameterSchemaSpec`, KHP A5).
pub fn input_schema() -> Value {
    json!({
        "format": {
            "type": "string",
            "required": true,
            "enum": EXPORT_FORMATS.iter().map(|(extension, _)| *extension).collect::<Vec<_>>(),
            "description": "csv, or md for a Markdown table.",
        },
        "tableId": { "type": "integer", "description": "The table to export; default the first table." },
    })
}

/// Its parameters as the catalogue publishes them: the table by its id, as every read answers it.
pub fn published_input_schema() -> Value {
    let mut schema = input_schema();
    schema["tableId"] =
        json!({ "type": "string", "description": "The table to export, by its id (`table:…`, as table_inspect lists it); default the first table." });
    schema
}

/// [`output_schema`] as the catalogue publishes it: the table by its id.
pub fn published_output_schema(error_spec: Value) -> Value {
    let mut schema = output_schema(error_spec);
    schema["properties"]["tableId"] = json!({ "type": "string", "description": "The table exported, by its id." });
    schema
}

/// `params` as the catalogue publishes them ([`published_input_schema`]), as [`export`] takes them.
pub fn from_published(file: &TableFile, params: &Value) -> Result<Value, String> {
    let mut params = params.clone();
    if let Some(table) = params.get("tableId").filter(|table| !table.is_null()) {
        params["tableId"] = json!(agent_ids::local(file, Kind::Table, table, "tableId")?);
    }
    Ok(params)
}

/// [`export`]'s answer as the catalogue publishes it ([`published_output_schema`]).
pub fn to_published(file: &TableFile, mut answer: Value) -> Value {
    if let Some(table) = answer["tableId"].as_i64() {
        answer["tableId"] = agent_ids::of_local(file, Kind::Table, table);
    }
    answer
}

/// Its answer (a `ValueSchemaSpec`, KHP A1), or `{ error }` (A18).
pub fn output_schema(error_spec: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "format": { "type": "string" },
            "extension": { "type": "string" },
            "mime": { "type": "string" },
            "name": { "type": "string", "description": "The table's title." },
            "tableId": { "type": "integer" },
            "bytes": { "type": "integer", "description": "The file's size." },
            "data": { "type": "string", "description": "The file's bytes, base64." },
            "note": { "type": "string", "description": "Only when the call named no table and the file has several: the table exported and those left out (the first 8), each with its title, id and records." },
            "error": error_spec,
        },
    })
}

/// The UTF-8 mark a CSV file starts with: without it Excel on Windows reads the text in the
/// computer's own encoding.
const UTF8_MARK: char = '\u{feff}';

/// The file `params` asks for: `{ format, extension, mime, name, tableId, bytes, data }`, and a
/// `note` when it named none of several tables ([`left_out`]).
pub fn export(file: &TableFile, params: &Value) -> Result<Value, String> {
    let format = params["format"].as_str().unwrap_or_default();
    let Some((extension, mime)) = EXPORT_FORMATS.iter().find(|(extension, _)| *extension == format) else {
        return Err(if format.is_empty() {
            "missing `format`: csv or md".to_owned()
        } else {
            format!("cannot export `{format}`: the formats are csv or md")
        });
    };
    let (table_id, note) = match params.get("tableId") {
        None | Some(Value::Null) => {
            let tables = file.list_tables().map_err(error)?;
            (tables.first().map(|table| table.id).ok_or("the document has no table to export")?, left_out(file, &tables)?)
        }
        Some(id) => (id.as_i64().ok_or("`tableId` must be a table's id")?, None),
    };
    let name = file.get_table(table_id).map_err(|_| format!("no table {table_id}"))?.title;
    let content = match *extension {
        "csv" => format!("{UTF8_MARK}{}", records::export_csv(file, table_id).map_err(error)?.1),
        _ => records::export_markdown(file, table_id).map_err(error)?["content"].as_str().unwrap_or_default().to_owned(),
    };
    let mut answer = json!({
        "format": extension,
        "extension": extension,
        "mime": mime,
        "name": name,
        "tableId": table_id,
        "bytes": content.len(),
        "data": base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
    });
    if let Some(note) = note {
        answer["note"] = json!(note);
    }
    Ok(answer)
}

/// How many of the tables it leaves out a note names, and how many characters of a title.
const NOTED: usize = 8;
const NOTED_CHARS: usize = 60;

/// What an export left to take the first of `tables` says when there are others: an empty starter
/// table beside a full one gives a file of its header alone. The host puts it in the text of its
/// answer, on one line, whatever the titles hold.
fn left_out(file: &TableFile, tables: &[Table]) -> Result<Option<String>, String> {
    let [first, others @ ..] = tables else { return Ok(None) };
    let Some(next) = others.first() else { return Ok(None) };
    let id = |table: &Table| agent_ids::of_local(file, Kind::Table, table.id);
    let named = |table: &Table| -> Result<String, String> {
        let mut title: String = table.title.chars().take(NOTED_CHARS).collect();
        if title.len() < table.title.len() {
            title.push('…');
        }
        let records = match file.count_records(table.id).map_err(error)? {
            1 => "1 record".to_owned(),
            count => format!("{count} records"),
        };
        // `{:?}`: quoted, a line break or a quote inside it escaped.
        Ok(format!("{title:?} ({}, {records})", id(table).as_str().unwrap_or_default()))
    };
    let mut rest = others.iter().take(NOTED).map(named).collect::<Result<Vec<_>, _>>()?.join(", ");
    if others.len() > NOTED {
        rest.push_str(&format!(" and {} more, which table_inspect lists", others.len() - NOTED));
    }
    Ok(Some(format!(
        "It holds the first table, {}. Not in it: {rest}. To export another: options {}.",
        named(first)?,
        json!({ "tableId": id(next) })
    )))
}
