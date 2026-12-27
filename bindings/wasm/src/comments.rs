//! Comment threads on a table (KitModel M23, KitCommon CM-C): the shared comment commands of
//! `kition_kit::comments` (one contract for every kit: `thread:…` and `comment:…` ids, `{ id }`
//! answers, a comment written as its caller), on the shared `CommentThread` and `Comment` objects
//! beside the tables (nothing in a table points at a thread). The table gives only its anchor
//! ([`TableAnchors`]), `kdm.CommentAnchor` on records and fields of one table:
//!
//! - a cell: `{ ids: ["record:…"], field: "field:…" }`; the cells of one field in several records:
//!   `{ ids: ["record:…", …], field: "field:…" }`;
//! - a range of cells over several fields: `{ ids: ["record:…", …, "field:…", …] }`, the records
//!   first, then the fields;
//! - whole records: `{ ids: ["record:…", …] }`; whole fields: `{ ids: ["field:…", …] }`.
//!
//! `page` is the table (`table:…`), filled in from the records and fields; `quote` the words of the
//! cell's text that were selected when the thread was made (with one record and `field` only: the
//! thread is on the cell and carries them, a table does not anchor a thread to a range of a cell's
//! text); `label` a short name of the place. The ids are the ones `table_inspect` reads, and the
//! anchor reads back as it was written. A thread whose records or fields are all gone stays, and
//! `comment.list` marks it `orphaned: true` ([`orphaned`]).

use kition_kit::kdm::comment::CommentAnchor;
use kition_kit::kdm::{ObjectId, Tx};
use kition_kit::session::{KitError, Result};
use kition_table_file::{ObjectKind, TableFile};
use serde_json::{Value, json};

/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;
/// The most records and fields one anchor names.
pub const MAX_ANCHOR_IDS: usize = 500;
/// The longest quote, in characters.
pub const MAX_QUOTE: usize = 2000;

const RECORD: &str = "record:";
const FIELD: &str = "field:";
const TABLE: &str = "table:";

fn invalid(message: impl Into<String>) -> KitError {
    KitError::new(format!("invalid-params: {}", message.into()))
}

fn not_found(message: impl Into<String>) -> KitError {
    KitError::new(format!("not-found: {}", message.into()))
}

/// The table's comment anchor (the module's forms).
pub struct TableAnchors;

/// The table whose list `list` (`records` or `fields`) holds `id`, in the transaction.
fn table_holding(tx: &Tx<'_>, id: &ObjectId, list: &str) -> Result<Option<ObjectId>> {
    for table in tx.objects_of_type("Table") {
        if tx.list_items(&table, list)?.contains(id) {
            return Ok(Some(table));
        }
    }
    Ok(None)
}

/// A string member of the anchor, trimmed to nothing when blank, at most `max` characters.
fn text(fields: &serde_json::Map<String, Value>, key: &str, max: usize) -> Result<Option<String>> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.chars().count() > max => Err(invalid(format!("`anchor.{key}` is longer than {max} characters"))),
        Some(Value::String(value)) => Ok(Some(value.clone()).filter(|value| !value.trim().is_empty())),
        Some(_) => Err(invalid(format!("`anchor.{key}` is a string"))),
    }
}

impl kition_kit::comments::Anchors for TableAnchors {
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "x-khp-type": "kdm.CommentAnchor",
            "description": "Where the thread is, in one table: { ids: [\"record:…\"], field: \"field:…\" } on cells of one field, { ids: [records…, fields…] } on a range of cells, { ids: [records] } on whole records, { ids: [fields] } on whole fields",
            "properties": {
                "ids": { "type": "array", "items": { "type": "string" }, "required": true, "description": "The records (`record:…`), then the fields (`field:…`), all of one table" },
                "field": { "type": "string", "description": "The field (`field:…`) of the cells, when the ids are records only" },
                "page": { "type": "string", "description": "The table (`table:…`); filled in from the records and fields" },
                "quote": { "type": "string", "description": "The words of the cell's text the thread is about, as they were when it was made (one record and `field` only)" },
                "label": { "type": "string", "description": "A short name of the place, shown with the thread" },
            },
        })
    }

    fn notation(&self) -> String {
        "{ ids: string[], field?: string, page?: string, quote?: string, label?: string }".to_owned()
    }

    fn check(&self, tx: &Tx<'_>, value: &Value) -> Result<CommentAnchor> {
        let form = "`anchor` is { ids: [\"record:…\"], field: \"field:…\" } on cells, { ids: [\"record:…\", \"field:…\"] } on a range, or { ids: [\"record:…\"] } or { ids: [\"field:…\"] } on whole records or fields";
        let Value::Object(fields) = value else { return Err(invalid(form)) };
        if let Some(key) = fields.keys().filter(|key| !matches!(key.as_str(), "ids" | "field" | "page" | "quote" | "label")).min() {
            return Err(invalid(format!("`anchor.{key}` is not a member of a table anchor: {form}")));
        }
        let Some(Value::Array(items)) = fields.get("ids") else { return Err(invalid(form)) };
        if items.is_empty() {
            return Err(invalid(form));
        }
        if items.len() > MAX_ANCHOR_IDS {
            return Err(invalid(format!("`anchor.ids` names more than {MAX_ANCHOR_IDS} records and fields")));
        }
        let mut records: Vec<String> = Vec::new();
        let mut field_ids: Vec<String> = Vec::new();
        let mut table: Option<ObjectId> = None;
        let mut same_table = |found: ObjectId| -> Result<()> {
            if table.as_ref().is_some_and(|table| *table != found) {
                return Err(invalid("`anchor.ids` are records and fields of one table"));
            }
            table = Some(found);
            Ok(())
        };
        for item in items {
            let id = item.as_str().ok_or_else(|| invalid("`anchor.ids` holds `record:…` and `field:…` ids (strings)"))?;
            if records.iter().chain(&field_ids).any(|known| known == id) {
                continue;
            }
            if let Some(object) = id.strip_prefix(RECORD).filter(|rest| !rest.is_empty()) {
                if !field_ids.is_empty() {
                    return Err(invalid("`anchor.ids` lists the records first, then the fields"));
                }
                let object = ObjectId::from_string(object);
                let found = table_holding(tx, &object, "records")?.ok_or_else(|| not_found(format!("no record {id}")))?;
                same_table(found)?;
                records.push(id.to_owned());
            } else if let Some(object) = id.strip_prefix(FIELD).filter(|rest| !rest.is_empty()) {
                let object = ObjectId::from_string(object);
                let found = table_holding(tx, &object, "fields")?.ok_or_else(|| not_found(format!("no field {id}")))?;
                same_table(found)?;
                field_ids.push(id.to_owned());
            } else {
                return Err(invalid(format!("`anchor.ids` holds {id:?}: a record (`record:…`) or a field (`field:…`), as table_inspect gives them")));
            }
        }
        let field = match fields.get("field") {
            None | Some(Value::Null) => None,
            Some(Value::String(_)) if records.is_empty() || !field_ids.is_empty() => {
                return Err(invalid("`anchor.field` is the field of the cells of `anchor.ids`, which are records only"));
            }
            Some(Value::String(id)) => {
                let object =
                    id.strip_prefix(FIELD).filter(|rest| !rest.is_empty()).ok_or_else(|| invalid("`anchor.field` is a field's id, `field:…`"))?;
                let found = table_holding(tx, &ObjectId::from_string(object), "fields")?.ok_or_else(|| not_found(format!("no field {id}")))?;
                same_table(found)?;
                Some(id.clone())
            }
            Some(_) => return Err(invalid("`anchor.field` is a field's id, `field:…`")),
        };
        let table = table.ok_or_else(|| invalid(form))?;
        let page = format!("{TABLE}{}", table.as_str());
        match fields.get("page") {
            None | Some(Value::Null) => {}
            Some(Value::String(named)) if *named == page => {}
            Some(Value::String(_)) => return Err(invalid("`anchor.page` is not the table of `anchor.ids`")),
            Some(_) => return Err(invalid("`anchor.page` is the table's id, `table:…`")),
        }
        let quote = text(fields, "quote", MAX_QUOTE)?;
        if quote.is_some() && (field.is_none() || records.len() != 1) {
            return Err(invalid("`anchor.quote` is the words of one cell's text: it needs one record in `anchor.ids` and `anchor.field`"));
        }
        let label = text(fields, "label", MAX_LABEL)?;
        records.extend(field_ids);
        Ok(CommentAnchor { ids: records, field, page: Some(page), quote, label, ..CommentAnchor::default() })
    }
}

/// Whether the place of `anchor` is gone: its table, every record it names, or every field it
/// names (its `field` among them) deleted. A thread on a cell is orphaned when its record or its
/// field goes; a thread on a range while one of its records and one of its fields are left.
pub fn orphaned(file: &TableFile, anchor: &CommentAnchor) -> bool {
    let table = anchor.page.as_deref().and_then(|page| page.strip_prefix(TABLE));
    if table.is_some_and(|table| file.live_local_id(ObjectKind::Table, table).is_none()) {
        return true;
    }
    let live = |kind: ObjectKind, id: &str| file.owner_table_tool_id(kind, id).is_some_and(|owner| table.is_none_or(|table| owner == table));
    let records: Vec<&str> = anchor.ids.iter().filter_map(|id| id.strip_prefix(RECORD)).collect();
    let fields: Vec<&str> = anchor.ids.iter().chain(anchor.field.iter()).filter_map(|id| id.strip_prefix(FIELD)).collect();
    if records.is_empty() && fields.is_empty() {
        return true;
    }
    (!records.is_empty() && !records.iter().any(|id| live(ObjectKind::Record, id)))
        || (!fields.is_empty() && !fields.iter().any(|id| live(ObjectKind::Field, id)))
}

/// `comment.list { resolved?, author? }` → `{ threads }`: kition-sdk's list
/// (`kition_kit::comments::list`), with `orphaned: true` on a thread whose place is gone
/// ([`orphaned`], KitCommon CM-C4).
pub fn list(file: &TableFile, params: &Value) -> Result<Value> {
    let mut listed = kition_kit::comments::list(file.kdm_state(), params)?;
    for thread in listed.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
        let gone = thread
            .get("anchor")
            .cloned()
            .and_then(|anchor| serde_json::from_value::<CommentAnchor>(anchor).ok())
            .is_none_or(|anchor| orphaned(file, &anchor));
        if gone && let Some(fields) = thread.as_object_mut() {
            fields.insert("orphaned".into(), json!(true));
        }
    }
    Ok(listed)
}
