//! The commands every kit answers with the same id and parameters (KitCommon 1.0, section 3)
//! that the table file has beyond `file.export`, `file.render` and `file.outline`:
//!
//! - `file.inspect` reads the whole file: what [`kition_kit::KitDocument::inspect`] answers (its
//!   tables with their fields, views, record counts and first records, its dashboards).
//! - `file.properties` reads the file's facts (`{ facts, metadata }`, section 3.1): how many
//!   tables, fields, records, views and dashboards it holds. A table file has no metadata a
//!   person may change, so `metadata` is empty and a `set` that names a key is refused.
//! - `file.import` brings a CSV, TSV or XLSX file into the document as a new table, its fields'
//!   types read from the file (the import's `schema_mode` `auto`). `path` is a typed file
//!   parameter (`files::FILES`): a host lends the file, and the engine never sees a path.
//!
//! The first two read only and answer at the top level; `file.import` writes as one undo step
//! through `file.runImport` and answers as it does (`{ result, change }`).

use base64::Engine as _;
use kition_table_file::TableFile;
use serde_json::{Map, Value, json};

use crate::error;

/// The command ids.
pub const INSPECT_COMMAND: &str = "file.inspect";
pub const PROPERTIES_COMMAND: &str = "file.properties";
pub const IMPORT_COMMAND: &str = "file.import";

/// The extensions `file.import` reads.
pub const IMPORT_EXTENSIONS: &[&str] = &["csv", "tsv", "xlsx"];

/// `file.inspect`'s parameters: none.
pub fn inspect_input_schema() -> Value {
    json!({})
}

/// `file.inspect`'s answer (a `ValueSchemaSpec`, KHP A1), or `{ error }` (A18).
pub fn inspect_output_schema(error_spec: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "tables": { "type": "array", "items": { "type": "json" }, "description": "Each table with its fields, views, record count and first records (the rest a page at a time with file.read)." },
            "dashboards": { "type": "array", "items": { "type": "json" }, "description": "Each dashboard with its id, title and number of widgets." },
            "canUndo": { "type": "boolean" },
            "canRedo": { "type": "boolean" },
            "readOnly": { "oneOf": [{ "type": "string" }, { "type": "null" }], "description": "Why the document is read-only, or null." },
            "error": error_spec,
        },
    })
}

/// `file.properties`' parameters.
pub fn properties_input_schema() -> Value {
    json!({
        "set": {
            "type": "object",
            "additionalProperties": true,
            "description": "Metadata to change, by key. A table file has none a person may change, so only an empty object is taken.",
        },
    })
}

/// `file.properties`' answer, or `{ error }` (A18).
pub fn properties_output_schema(error_spec: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "facts": {
                "type": "array",
                "description": "The file's facts, in order: tables, fields, records, views, dashboards.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "label": { "type": "string" },
                        "value": { "type": "string" },
                    },
                },
            },
            "metadata": { "type": "object", "additionalProperties": true, "description": "The metadata a person may change: none in a table file." },
            "error": error_spec,
        },
    })
}

/// `file.properties`: `{ facts, metadata }`; a `set` that names a key is refused.
pub fn properties(file: &TableFile, params: &Value) -> Result<Value, String> {
    if let Some(set) = params.get("set").filter(|set| !set.is_null()) {
        let Some(set) = set.as_object() else { return Err("invalid params: set is an object of metadata".into()) };
        if let Some(key) = set.keys().next() {
            return Err(format!("invalid params: a table file has no metadata `{key}` to change"));
        }
    }
    let tables = file.list_tables().map_err(error)?;
    let mut fields = 0;
    let mut views = 0;
    let mut records = 0;
    for table in &tables {
        fields += table.fields.len();
        views += table.views.len();
        records += file.count_records(table.id).map_err(error)?;
    }
    let dashboards = file.list_dashboards().map_err(error)?.len();
    let fact = |label: &str, value: String| json!({ "label": label, "value": value });
    Ok(json!({
        "facts": [
            fact("Tables", tables.len().to_string()),
            fact("Fields", fields.to_string()),
            fact("Records", records.to_string()),
            fact("Views", views.to_string()),
            fact("Dashboards", dashboards.to_string()),
        ],
        "metadata": Map::new(),
    }))
}

/// `file.import`'s parameters: `path` is a typed file (KHP A28), as `files::FILES` declares it.
pub fn import_input_schema() -> Value {
    json!({
        "path": { "type": "file", "access": "read", "accept": IMPORT_EXTENSIONS, "required": true, "description": "The CSV, TSV or XLSX file to bring in as a new table." },
        "title": { "type": "string", "description": "The new table's title; default the file's name without its extension." },
        "sheet": { "type": "string", "description": "The sheet of an XLSX file; default its first." },
    })
}

/// What `file.runImport` takes for `file.import`'s call: the file's bytes and a new table. A lent
/// path names its format by its extension; a granted file's handle (`fh_…`) names nothing, so its
/// bytes do: a ZIP is an XLSX workbook, a first line with tabs and no commas TSV, else CSV.
pub fn import_request(params: &Value, document_id: i64) -> Result<Value, String> {
    let path =
        params.get("path").and_then(Value::as_str).filter(|path| !path.trim().is_empty()).ok_or("invalid params: path names the file to import")?;
    let named = (!kition_kit::host::is_handle(path)).then(|| path.rsplit(['/', '\\']).next().unwrap_or(path));
    let extension = named.map(|name| name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default());
    if let (Some(name), Some(extension)) = (named, &extension)
        && !IMPORT_EXTENSIONS.contains(&extension.as_str())
    {
        return Err(format!("invalid params: cannot import `{name}`: the formats are csv, tsv or xlsx"));
    }
    let bytes = kition_kit::host::read(path)?;
    let extension = extension.unwrap_or_else(|| sniff(&bytes).to_owned());
    let stem = named.map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem));
    let title = params.get("title").and_then(Value::as_str).map(str::trim).filter(|title| !title.is_empty()).or(stem).unwrap_or(DEFAULT_TITLE);
    let file_name = named.map_or_else(|| format!("{title}.{extension}"), str::to_owned);
    let mut request = json!({
        "fileName": file_name,
        "content": base64::engine::general_purpose::STANDARD.encode(bytes),
        "target": { "kind": "new_table", "document_id": document_id, "table_title": title },
        "write_mode": "append",
        "schema_mode": "auto",
    });
    if let Some(sheet) = params.get("sheet").and_then(Value::as_str) {
        request["sheet"] = json!(sheet);
    }
    Ok(request)
}

/// What `file.import` rests on, as the `file.runImport` call it makes declares it: a new table,
/// titled as the import titles it (the `title`, else the lent file's name, else the default), so
/// what it reads (the table names its new table's name is generated among) is known without the
/// file's bytes.
pub fn import_declared(params: &Value, document_id: i64) -> Value {
    let path = params.get("path").and_then(Value::as_str).unwrap_or_default();
    let named = (!path.is_empty() && !kition_kit::host::is_handle(path)).then(|| path.rsplit(['/', '\\']).next().unwrap_or(path));
    let stem = named.map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem));
    let title = params.get("title").and_then(Value::as_str).map(str::trim).filter(|title| !title.is_empty()).or(stem).unwrap_or(DEFAULT_TITLE);
    json!({
        "target": { "kind": "new_table", "document_id": document_id, "table_title": title },
        "write_mode": "append",
        "schema_mode": "auto",
    })
}

/// The title of a table imported from a granted file without a `title`: its handle names nothing.
const DEFAULT_TITLE: &str = "Imported table";

/// The format of a granted file's bytes: `xlsx` for a ZIP, `tsv` for a first line with tabs and no
/// commas, else `csv`.
fn sniff(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"PK\x03\x04") {
        return "xlsx";
    }
    let line = bytes.split(|byte| *byte == b'\n').next().unwrap_or_default();
    if line.contains(&b'\t') && !line.contains(&b',') { "tsv" } else { "csv" }
}
