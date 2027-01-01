//! Writing an import into an open table document: the target table (new, or an existing one whose
//! schema is adapted), the values converted to the field types, and the records written in
//! batches (appended, replacing the table's records, or upserted by key fields).

use std::collections::{HashMap, HashSet};

use kition_table_api::tables::{FieldSeed, TableSeed, ViewSeed, seed_to_spec};
use kition_table_file::{FIELD_TYPES, Field, FieldPatch, FieldSpec, TableFile, TableFileError, TableSpec, checkbox_word};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::nullable;
use crate::parse::{self, ImportField, ImportWarning, is_zero};

/// `DataImportResult`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    #[serde(skip_serializing_if = "is_zero")]
    pub document_id: i64,
    #[serde(skip_serializing_if = "is_zero")]
    pub table_id: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    pub rows_total: usize,
    pub rows_created: usize,
    pub rows_updated: usize,
    pub rows_skipped: usize,
    pub fields_created: usize,
    pub fields_updated: usize,
    pub warnings: Vec<ImportWarning>,
}

/// The execute request's `target`. `documentId` is not checked: the kit has one document.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    #[serde(default, deserialize_with = "nullable")]
    pub kind: String,
    #[serde(default, deserialize_with = "nullable")]
    pub path: String,
    #[serde(default, deserialize_with = "nullable")]
    pub table_title: String,
    #[serde(default, deserialize_with = "nullable")]
    pub document_id: i64,
    #[serde(default, deserialize_with = "nullable")]
    pub table_id: i64,
}

#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldOverride {
    #[serde(default, deserialize_with = "nullable")]
    pub index: i64,
    #[serde(default, deserialize_with = "nullable")]
    pub title: String,
    #[serde(default, rename = "kind", deserialize_with = "nullable")]
    pub field_type: String,
    #[serde(default)]
    pub options: Option<Map<String, Value>>,
}

/// `DataImportExecuteRequest`. `importToken` is optional here (see [`crate::import_token`]);
/// `idempotencyKey` is accepted and unused (a run is one synchronous request).
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteRequest {
    #[serde(default, deserialize_with = "nullable")]
    pub import_token: String,
    #[serde(default, deserialize_with = "nullable")]
    pub target: Target,
    #[serde(default, deserialize_with = "nullable")]
    pub write_mode: String,
    #[serde(default, deserialize_with = "nullable")]
    pub schema_mode: String,
    #[serde(default, deserialize_with = "nullable")]
    pub unique_by: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub field_overrides: Vec<FieldOverride>,
    #[serde(default, deserialize_with = "nullable")]
    pub idempotency_key: String,
}

/// Checks the request as Kition's route did. A `newDocument` target is a new table in the open
/// document (the kit holds one document): it needs `tableTitle`, and its `path` is not used.
pub fn validate(request: &ExecuteRequest) -> Result<(), &'static str> {
    if !matches!(request.write_mode.as_str(), "append" | "replace" | "upsert") {
        return Err("writeMode must be append, replace, or upsert");
    }
    if !matches!(request.schema_mode.as_str(), "auto" | "preserve" | "replace") {
        return Err("schemaMode must be auto, preserve, or replace");
    }
    let target = &request.target;
    match target.kind.as_str() {
        "existingTable" if target.table_id <= 0 => return Err("existingTable target requires tableId"),
        "newTable" | "newDocument" if target.table_title.trim().is_empty() => return Err("newTable target requires tableTitle"),
        "existingTable" | "newTable" | "newDocument" => {}
        _ => return Err("unsupported import target"),
    }
    if request.write_mode == "upsert" && request.unique_by.is_empty() {
        return Err("upsert requires uniqueBy fields");
    }
    Ok(())
}

/// The preview's fields with the request's overrides applied (title, type, options). Types an
/// import cannot fill (`attachment`, `formula`, `ai`) and unknown ones are ignored.
pub fn apply_overrides(fields: &[ImportField], overrides: &[FieldOverride]) -> Vec<ImportField> {
    let mut out = fields.to_vec();
    for item in overrides {
        let Some(field) = usize::try_from(item.index).ok().and_then(|i| out.get_mut(i)) else {
            continue;
        };
        if !item.title.trim().is_empty() {
            field.title = item.title.trim().to_owned();
        }
        if FIELD_TYPES.contains(&item.field_type.as_str()) && !matches!(item.field_type.as_str(), "attachment" | "formula" | "ai") {
            field.field_type = item.field_type.clone();
        }
        if let Some(options) = &item.options {
            field.options = Some(options.clone());
        }
    }
    out
}

/// Fills select choices from the data when a select field has no options.
pub fn ensure_select_options(fields: &mut [ImportField], rows: &[Vec<String>]) {
    for (index, field) in fields.iter_mut().enumerate() {
        if !matches!(field.field_type.as_str(), "singleSelect" | "multiSelect") || field.options.is_some() {
            continue;
        }
        let mut seen = HashSet::new();
        let mut choices = Vec::new();
        for row in rows {
            let Some(cell) = row.get(index) else { continue };
            for raw in cell.split(',') {
                let value = raw.trim();
                if !value.is_empty() && choices.len() < 50 && seen.insert(value.to_owned()) {
                    choices.push(Value::String(value.to_owned()));
                }
            }
        }
        let mut options = Map::new();
        options.insert("choices".into(), Value::Array(choices));
        field.options = Some(options);
    }
}

fn field_seeds(fields: &[ImportField]) -> Vec<FieldSeed> {
    fields
        .iter()
        .enumerate()
        .map(|(index, f)| FieldSeed {
            title: f.title.clone(),
            field_type: f.field_type.clone(),
            primary: index == 0,
            options: f.options.clone().map_or(Value::Null, Value::Object),
            ..FieldSeed::default()
        })
        .collect()
}

/// The new table an import creates: one field per column (the first is primary) and an `All`
/// grid view.
pub fn import_table_spec(title: &str, fields: &[ImportField]) -> TableSpec {
    seed_to_spec(&TableSeed {
        title: title.to_owned(),
        fields: field_seeds(fields),
        views: vec![ViewSeed { title: "All".into(), view_type: "grid".into(), config: Value::Null }],
        ..TableSeed::default()
    })
}

/// Writes the import into `file` as its current origin. `rows` is the source's normalized rows,
/// header first; `fields` the preview's fields with the overrides applied.
pub fn write_import(
    file: &mut TableFile,
    document_id: i64,
    path: &str,
    mut request: ExecuteRequest,
    rows: &[Vec<String>],
    mut fields: Vec<ImportField>,
) -> Result<ImportResult, String> {
    if rows.is_empty() || fields.is_empty() {
        return Err("import source does not contain fields".into());
    }
    let data = rows.get(1..).unwrap_or_default();
    ensure_select_options(&mut fields, data);
    let (table, fields_created, fields_updated) = if matches!(request.target.kind.as_str(), "newTable" | "newDocument") {
        let table = file.create_table(&import_table_spec(&request.target.table_title, &fields)).map_err(|e| e.to_string())?;
        (table, fields.len(), 0)
    } else {
        let table = file.get_table(request.target.table_id).map_err(|_| "Table does not exist".to_owned())?;
        let replaced = replaces_schema(file, &request, &table.fields).map_err(|e| e.to_string())?;
        let (created, updated) = prepare_schema(file, &table.fields, table.id, &fields, replaced).map_err(|e| e.to_string())?;
        if replaced {
            request.write_mode = "replace".into();
        }
        (file.get_table(table.id).map_err(|e| e.to_string())?, created, updated)
    };
    let warnings = checkbox_warnings(&table.fields, &fields, data);
    let (created, updated, skipped) = write_rows(file, table.id, &table.fields, &fields, data, &request)?;
    Ok(ImportResult {
        document_id,
        table_id: table.id,
        path: path.to_owned(),
        rows_total: data.len(),
        rows_created: created,
        rows_updated: updated,
        rows_skipped: skipped,
        fields_created,
        fields_updated,
        warnings,
    })
}

/// The default table shape every new document starts with.
fn is_default_schema(fields: &[Field]) -> bool {
    matches!(fields, [title, status, notes]
        if title.title == "Title" && title.field_type == "text"
            && status.title == "Status" && status.field_type == "singleSelect"
            && notes.title == "Notes" && notes.field_type == "longText")
}

/// Whether an import into a table whose fields are `existing` takes the file's columns as its
/// fields, which deletes its records. `replace` asks for it. `auto` does it in a table still in the
/// default shape where nothing is lost: the records are replaced anyway, or none of them holds
/// anything. The import asks this as it writes, and what the request rests on asks the same.
pub fn replaces_schema(file: &TableFile, request: &ExecuteRequest, existing: &[Field]) -> kition_table_file::Result<bool> {
    Ok(match request.schema_mode.as_str() {
        "replace" => true,
        "auto" if is_default_schema(existing) => {
            request.write_mode == "replace" || file.list_records(request.target.table_id)?.iter().all(|record| record.values.values().all(is_empty))
        }
        _ => false,
    })
}

/// Whether a cell's value is empty, as the editor reads it (`holdsNothing`, `web/src/fileImport.ts`).
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

/// Adapts the target table's schema. Returns (created, updated).
///
/// `replaced` ([`replaces_schema`]) retitles and retypes the existing fields in order, adds the
/// rest, and deletes the extra non-primary fields; otherwise every column without a field of its
/// title (case-insensitive) gets a new field.
pub fn prepare_schema(
    file: &mut TableFile,
    existing: &[Field],
    table_id: i64,
    fields: &[ImportField],
    replaced: bool,
) -> kition_table_file::Result<(usize, usize)> {
    let (mut created, mut updated) = (0, 0);
    let options = |f: &ImportField| f.options.clone().map_or(Value::Null, Value::Object);
    if replaced {
        for (current, field) in existing.iter().zip(fields) {
            file.update_field(
                table_id,
                current.id,
                &FieldPatch {
                    title: Some(field.title.clone()),
                    field_type: Some(field.field_type.clone()),
                    options: Some(options(field)),
                    ..FieldPatch::default()
                },
            )?;
            updated += 1;
        }
        for (index, field) in fields.iter().enumerate().skip(existing.len()) {
            file.create_field(
                table_id,
                &FieldSpec {
                    title: field.title.clone(),
                    field_type: field.field_type.clone(),
                    options: options(field),
                    order: Some(i64::try_from(index + 1).unwrap_or(i64::MAX)),
                    ..FieldSpec::default()
                },
            )?;
            created += 1;
        }
        for current in existing.iter().skip(fields.len()) {
            if !current.is_primary {
                file.delete_field(table_id, current.id)?;
            }
        }
        return Ok((created, updated));
    }
    let titles: HashSet<String> = existing.iter().map(|f| f.title.to_lowercase()).collect();
    for field in fields {
        if titles.contains(&field.title.to_lowercase()) {
            continue;
        }
        file.create_field(
            table_id,
            &FieldSpec { title: field.title.clone(), field_type: field.field_type.clone(), options: options(field), ..FieldSpec::default() },
        )?;
        created += 1;
    }
    Ok((created, updated))
}

/// The upsert key of `values` over the `uniqueBy` fields (by title or name, case-insensitive);
/// empty when a key field is unknown or empty.
pub fn values_key(fields: &[Field], values: &Map<String, Value>, unique_by: &[String]) -> String {
    let mut names: HashMap<String, String> = HashMap::new();
    for field in fields {
        names.insert(field.title.to_lowercase(), field.name.clone());
        names.insert(field.name.to_lowercase(), field.name.clone());
    }
    let mut parts = Vec::with_capacity(unique_by.len());
    for title in unique_by {
        let Some(name) = names.get(&title.trim().to_lowercase()) else {
            return String::new();
        };
        // Keep scalar matching by text, but retain the boundaries of choices and fields.
        // A choice can contain spaces, and a text field can contain any separator.
        let part = match values.get(name) {
            None => return String::new(),
            Some(value) if is_empty(value) => return String::new(),
            Some(Value::String(text)) => Value::String(text.trim().to_owned()),
            Some(Value::Number(n)) => Value::String(n.as_f64().map(crate::format_float).unwrap_or_else(|| n.to_string())),
            Some(Value::Bool(b)) => Value::String(b.to_string()),
            Some(value) => value.clone(),
        };
        parts.push(part);
    }
    if parts.is_empty() { String::new() } else { Value::Array(parts).to_string() }
}

/// Rows written per transaction by an import.
pub const IMPORT_BATCH: usize = 500;

/// The field each source column fills, by its title; `None` for a column no field has the title of.
fn column_fields<'f>(fields: &'f [Field], source_fields: &[ImportField]) -> Vec<Option<&'f Field>> {
    let by_title: HashMap<String, &Field> = fields.iter().map(|f| (f.title.trim().to_lowercase(), f)).collect();
    source_fields.iter().map(|source| by_title.get(&source.title.trim().to_lowercase()).copied()).collect()
}

/// Maps one source row through the same title and type resolution the import writes. An empty cell
/// is left out, and so is a checkbox's that says neither yes nor no ([`checkbox_warnings`] counts
/// those): an update keeps what the record has.
pub fn row_values(fields: &[Field], source_fields: &[ImportField], row: &[String]) -> Map<String, Value> {
    column_fields(fields, source_fields)
        .into_iter()
        .zip(row)
        .filter_map(|(field, cell)| {
            let field = field.filter(|_| !cell.is_empty())?;
            let value = parse::coerce_value(cell, &field.field_type);
            let unsaid = field.field_type == "checkbox" && value.is_null();
            (!unsaid).then(|| (field.name.clone(), value))
        })
        .collect()
}

/// The code of the warning about the cells of a checkbox field that say neither yes nor no.
pub const CHECKBOX_UNREAD: &str = "checkbox_unread";

/// A warning for each column with cells that say neither yes nor no of their checkbox, with how
/// many there are: [`row_values`] leaves them out.
fn checkbox_warnings(fields: &[Field], source_fields: &[ImportField], rows: &[Vec<String>]) -> Vec<ImportWarning> {
    let unread = |column: usize| {
        let cells = rows.iter().filter_map(|row| row.get(column));
        cells.filter(|cell| !cell.is_empty() && checkbox_word(cell).is_none()).count()
    };
    let columns = column_fields(fields, source_fields).into_iter().enumerate();
    columns
        .filter_map(|(column, field)| Some((column, field.filter(|field| field.field_type == "checkbox")?)))
        .filter_map(|(column, field)| {
            let say = match unread(column) {
                0 => return None,
                1 => format!("1 cell of the checkbox field \"{}\" says neither yes nor no and was", field.title),
                count => format!("{count} cells of the checkbox field \"{}\" say neither yes nor no and were", field.title),
            };
            Some(ImportWarning {
                code: CHECKBOX_UNREAD.into(),
                message: format!("{say} left out: the box of an updated record stays as it was, a new record's is unchecked."),
                severity: "warning".into(),
                row: 0,
                column: i64::try_from(column + 1).unwrap_or_default(),
            })
        })
        .collect()
}

/// Writes `rows` (data rows, no header) into the table: `replace` deletes its records first,
/// `upsert` updates the record with the same key, only the cells the row has (and skips rows
/// without a key), and new records are created up to [`IMPORT_BATCH`] at a time. Answers (created,
/// updated, skipped).
pub fn write_rows(
    file: &mut TableFile,
    table_id: i64,
    fields: &[Field],
    source_fields: &[ImportField],
    rows: &[Vec<String>],
    request: &ExecuteRequest,
) -> Result<(usize, usize, usize), String> {
    let map_err = |e: TableFileError| e.to_string();
    if request.write_mode == "replace" {
        let keys: Vec<String> = file.list_records(table_id).map_err(map_err)?.into_iter().map(|record| record.row_key).collect();
        file.bulk_delete_records(table_id, &keys).map_err(map_err)?;
    }
    let mut existing: HashMap<String, i64> = HashMap::new();
    let upsert = request.write_mode == "upsert";
    if upsert {
        for record in file.list_records(table_id).map_err(map_err)? {
            let key = values_key(fields, &record.values, &request.unique_by);
            if !key.is_empty() {
                existing.insert(key, record.id);
            }
        }
    }
    let (mut created, mut updated, mut skipped) = (0, 0, 0);
    // New records are written in batches: one transaction each, not one per row.
    let mut pending: Vec<Map<String, Value>> = Vec::new();
    let mut pending_keys: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let values = row_values(fields, source_fields, row);
        let key = upsert.then(|| values_key(fields, &values, &request.unique_by));
        // create_records returns the records in input order.
        if pending.len() >= IMPORT_BATCH {
            let records = file.create_records(table_id, &pending).map_err(map_err)?;
            existing.extend(pending_keys.drain().map(|(key, index)| (key, records[index].id)));
            pending.clear();
        }
        if let Some(key) = key {
            if key.is_empty() {
                skipped += 1;
                continue;
            }
            // The record this row updates is not written yet: it takes the row's cells while it waits.
            // Writing it first would be a transaction for each key that comes again.
            if let Some(waiting) = pending_keys.get(&key).and_then(|at| pending.get_mut(*at)) {
                waiting.extend(values);
                updated += 1;
                continue;
            }
            if let Some(record) = existing.get(&key) {
                file.update_record(table_id, *record, &values, None).map_err(map_err)?;
                updated += 1;
                continue;
            }
            pending_keys.insert(key, pending.len());
        }
        pending.push(values);
        created += 1;
    }
    if !pending.is_empty() {
        file.create_records(table_id, &pending).map_err(map_err)?;
    }
    Ok((created, updated, skipped))
}
