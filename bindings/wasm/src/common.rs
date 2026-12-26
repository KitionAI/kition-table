//! The commands every kit answers with the same id and parameters (KitCommon 1.0, section 3)
//! that the table file has beyond `file.export`, `file.render` and `file.outline`:
//!
//! - `file.inspect` reads the whole file: what [`kition_kit::KitDocument::inspect`] answers (its
//!   tables with their fields, views, record counts and first records, its dashboards).
//! - `file.properties` reads the file's facts (`{ facts, metadata }`, section 3.1): how many
//!   tables, fields, records, views and dashboards it holds. A table file has no metadata a
//!   person may change, so `metadata` is empty and a `set` that names a key is refused.
//! - `file.import` brings a CSV, TSV or workbook (XLSX, XLSM, XLS, ODS) file into the document as
//!   a new table, its fields' types read from the file (the import's `schemaMode` `auto`). `path` is a typed file
//!   parameter (`files::FILES`): a host lends the file, and the engine never sees a path.
//!
//! The first two read only and answer at the top level; `file.import` writes
//! through `file.runImport`, one undo step of whoever runs it, and answers as it does (`{ result, change }`).

use base64::Engine as _;
use kition_table_file::TableFile;
use serde_json::{Map, Value, json};

use crate::error;

/// The command ids.
pub const INSPECT_COMMAND: &str = "file.inspect";
pub const PROPERTIES_COMMAND: &str = "file.properties";
pub const IMPORT_COMMAND: &str = "file.import";

/// The extensions `file.import` reads.
pub const IMPORT_EXTENSIONS: &[&str] = &["csv", "tsv", "xlsx", "xlsm", "xls", "ods"];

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
            "readOnly": { "type": "string", "description": "Why the document is read-only; left out when it is writable." },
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
        "path": { "type": "file", "access": "read", "accept": IMPORT_EXTENSIONS, "required": true, "description": "The CSV, TSV or workbook (XLSX, XLSM, XLS, ODS) file to bring in." },
        "table": { "type": "string", "description": "The table whose records it adds to or replaces, by its id (`table:…`); each column goes into the field of the same title (any case), and a column no field has becomes a new field at the end. Left out: a new table, titled with the file's name (change it with table.set), its fields made from the columns." },
        "writeMode": { "type": "string", "enum": ["append", "replace"], "description": "With `table`: `append` (left out) adds the file's rows as new records after the table's records; the table's fields and records stay as they are. `replace` deletes the table's records, then adds the file's rows; the fields stay, except in a table still in the starter shape (Title, Status, Notes), whose fields take the file's columns' titles and kinds in order (a starter field the file has no column for is deleted, the primary field stays)." },
        "sheet": { "type": "string", "description": "The sheet of a workbook; left out, its first visible one." },
    })
}

/// The table `file.import` names (`table`, a typed id), if any.
fn import_table(file: &TableFile, params: &Value) -> Result<Option<i64>, String> {
    params.get("table").map(|value| crate::agent_ids::local(file, crate::agent_ids::Kind::Table, value, "table")).transpose()
}

/// The engine's `schemaMode` for an agent's import: a new table takes its fields from the file
/// (`auto`); `append` into a table never changes its fields or its records (`preserve`: a column
/// no field has the title of becomes a new field, nothing else changes); `replace` deletes the
/// table's records first, and a table still in the starter shape (Title, Status, Notes) takes the
/// file's columns as its fields (`auto`, the one mode that changes existing fields).
fn schema_mode(table: Option<i64>, mode: &str) -> &'static str {
    match (table, mode) {
        (Some(_), "append") => "preserve",
        _ => "auto",
    }
}

/// What `file.runImport` takes for `file.import {path, table?, writeMode?, sheet?}`: the file's
/// bytes and a new table, or the table it names. A lent path names its format by its extension;
/// a granted file's handle (`fh_…`) names nothing, so its bytes do (see `sniff`).
pub fn import_request(file: &TableFile, params: &Value, document_id: i64) -> Result<Value, String> {
    let path = params.get("path").and_then(Value::as_str).filter(|path| !path.trim().is_empty()).ok_or("`path` names the file to import")?;
    let mode = match params.get("writeMode") {
        None => "append",
        Some(Value::String(mode)) if matches!(mode.as_str(), "append" | "replace") => mode.as_str(),
        Some(other) => return Err(format!("`writeMode` is {other}: `append` (add the rows) or `replace` (replace the table's records)")),
    };
    let table = import_table(file, params)?;
    if table.is_none() && params.get("writeMode").is_some() {
        return Err("`writeMode` goes with `table`: a new table takes every row".into());
    }
    let named = (!kition_kit::host::is_handle(path)).then(|| path.rsplit(['/', '\\']).next().unwrap_or(path));
    let extension = named.map(|name| name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default());
    if let (Some(name), Some(extension)) = (named, &extension)
        && !IMPORT_EXTENSIONS.contains(&extension.as_str())
    {
        return Err(format!("cannot import `{name}`: the formats are csv, tsv or xlsx, and the workbooks xlsm, xls and ods"));
    }
    let bytes = kition_kit::host::read(path)?;
    let extension = extension.unwrap_or_else(|| sniff(&bytes).to_owned());
    let stem = named.map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem));
    let title = stem.unwrap_or(DEFAULT_TITLE);
    let file_name = named.map_or_else(|| format!("{title}.{extension}"), str::to_owned);
    let mut request = json!({
        "fileName": file_name,
        "content": base64::engine::general_purpose::STANDARD.encode(bytes),
        "writeMode": mode,
        "schemaMode": schema_mode(table, mode),
    });
    request["target"] = match table {
        Some(table) => json!({ "kind": "existingTable", "tableId": table }),
        None => json!({ "kind": "newTable", "documentId": document_id, "tableTitle": title }),
    };
    if let Some(sheet) = params.get("sheet").and_then(Value::as_str) {
        request["sheet"] = json!(sheet);
    }
    Ok(request)
}

/// What `file.import` rests on, as the `file.runImport` call it makes declares it: that call
/// itself, with the file's bytes, when the lent file can be read (an import into a table reads the
/// table's fields in order to map the file's columns, so it rests on them); else a new table,
/// titled with the lent file's name (else the default), so what it reads (the table names its new
/// table's name is generated among) is known without the file's bytes; or the table it names.
pub fn import_declared(file: &TableFile, params: &Value, document_id: i64) -> Value {
    if let Ok(request) = import_request(file, params, document_id) {
        return request;
    }
    let mode = params.get("writeMode").and_then(Value::as_str).unwrap_or("append");
    if let Ok(Some(table)) = import_table(file, params) {
        return json!({ "target": { "kind": "existingTable", "tableId": table }, "writeMode": mode, "schemaMode": schema_mode(Some(table), mode) });
    }
    let path = params.get("path").and_then(Value::as_str).unwrap_or_default();
    let named = (!path.is_empty() && !kition_kit::host::is_handle(path)).then(|| path.rsplit(['/', '\\']).next().unwrap_or(path));
    let stem = named.map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem));
    let title = stem.unwrap_or(DEFAULT_TITLE);
    json!({
        "target": { "kind": "newTable", "documentId": document_id, "tableTitle": title },
        "writeMode": "append",
        "schemaMode": "auto",
    })
}

/// The title of a table imported from a granted file without a `title`: its handle names nothing.
const DEFAULT_TITLE: &str = "Imported table";

/// The format of a granted file's bytes: `xls` for an OLE compound file (Excel 97-2003), `ods` for
/// a ZIP whose first entry is the OpenDocument spreadsheet `mimetype`, `xlsx` for any other ZIP
/// (an `xlsm` reads the same), `tsv` for a first line with tabs and no commas, else `csv`.
fn sniff(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return "xls";
    }
    if bytes.starts_with(b"PK\x03\x04") {
        // The OpenDocument package stores `mimetype` first and uncompressed: its name at offset 30,
        // its content right after.
        let ods = b"mimetypeapplication/vnd.oasis.opendocument.spreadsheet";
        return if bytes.get(30..30 + ods.len()) == Some(&ods[..]) { "ods" } else { "xlsx" };
    }
    let line = bytes.split(|byte| *byte == b'\n').next().unwrap_or_default();
    if line.contains(&b'\t') && !line.contains(&b',') { "tsv" } else { "csv" }
}

#[cfg(test)]
mod sniff_tests {
    use super::sniff;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/formats/import/fixtures");

    #[test]
    fn a_granted_files_bytes_name_its_format() {
        let fixture = |name: &str| std::fs::read(format!("{FIXTURES}/{name}")).unwrap();
        assert_eq!(sniff(&fixture("scores.xls")), "xls");
        assert_eq!(sniff(&fixture("scores.ods")), "ods");
        assert_eq!(sniff(&fixture("scores.xlsx")), "xlsx");
        // A workbook with macros reads as any other OOXML workbook.
        assert_eq!(sniff(&fixture("scores.xlsm")), "xlsx");
        assert_eq!(sniff(b"Name\tScore\nAda\t10\n"), "tsv");
        assert_eq!(sniff(b"Name,Score\nAda,10\n"), "csv");
    }
}
