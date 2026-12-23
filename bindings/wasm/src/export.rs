//! `file.export`: one table as a CSV or Markdown file's bytes, base64, for the host to write
//! as a new file (Kit UI protocol `host/write` mode `export`, KHP A41). The editor's Export and the
//! agent's `table_export` (`kit.json` `agent.export`) run it; the engine writes no file and the
//! document does not change. It answers the file at the top level (`data`), not as a data-document
//! request's `{ result, change }`, because the host reads the file from the answer's `data`.
//! The editor names the table by its integer; an agent, and anyone through the headless kit, by
//! the id the reads answer (`table:…`, [`from_published`]).

use base64::Engine as _;
use kition_table_api::records;
use kition_table_file::TableFile;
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
            "error": error_spec,
        },
    })
}

/// The file `params` asks for: `{ format, extension, mime, name, tableId, bytes, data }`.
pub fn export(file: &TableFile, params: &Value) -> Result<Value, String> {
    let format = params["format"].as_str().unwrap_or_default();
    let Some((extension, mime)) = EXPORT_FORMATS.iter().find(|(extension, _)| *extension == format) else {
        return Err(if format.is_empty() {
            "missing `format`: csv or md".to_owned()
        } else {
            format!("cannot export `{format}`: the formats are csv or md")
        });
    };
    let table_id = match params.get("tableId") {
        None | Some(Value::Null) => file.list_tables().map_err(error)?.first().map(|table| table.id).ok_or("the document has no table to export")?,
        Some(id) => id.as_i64().ok_or("`tableId` must be a table's id")?,
    };
    let name = file.get_table(table_id).map_err(|_| format!("no table {table_id}"))?.title;
    let content = match *extension {
        "csv" => records::export_csv(file, table_id).map_err(error)?.1,
        _ => records::export_markdown(file, table_id).map_err(error)?["content"].as_str().unwrap_or_default().to_owned(),
    };
    Ok(json!({
        "format": extension,
        "extension": extension,
        "mime": mime,
        "name": name,
        "tableId": table_id,
        "bytes": content.len(),
        "data": base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
    }))
}
