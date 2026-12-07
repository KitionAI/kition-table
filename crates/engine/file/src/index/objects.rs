//! What the index reads of the replica's objects, and what a write applied to it reports
//! ([`TableChange`]).

use std::collections::{HashMap, HashSet};

use kition_kdm::{ObjectId, Replica};
use serde_json::{Map, Value};

use crate::kdm::cells;
use crate::kdm::model::BASE;
use crate::kdm::model::is_computed;
use crate::kdm::read::LinkData;
use crate::kdm::view_store;
use crate::source::Field;
use crate::{Result, TableFileError};

/// What one write changed, by integer id. Every list is sorted and holds no repeats.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TableChange {
    /// Tables whose own row changed: created, deleted, renamed, moved, or given a new primary
    /// field.
    pub tables: Vec<i64>,
    /// Tables whose fields were added, removed, updated, or reordered.
    pub schema: Vec<i64>,
    /// Views created, deleted, updated, or reordered, or whose column widths or visibility
    /// changed.
    pub views: Vec<i64>,
    /// `(table id, row key)` of records created or whose values changed, derived values included.
    pub records_upserted: Vec<(i64, String)>,
    pub records_deleted: Vec<(i64, String)>,
    /// Tables whose records' positions changed.
    pub records_reordered: Vec<i64>,
    /// A dashboard, or the base's list of them, changed.
    pub dashboards: bool,
}

/// A table's live fields, in order.
pub(crate) struct TableSchema {
    pub(crate) fields: Vec<Field>,
    /// Stored (not computed) fields: name by object id.
    stored: HashMap<String, String>,
    /// Stored fields `(name, id)` in name order, for history.
    pub(crate) stored_by_name: Vec<(String, i64)>,
    /// A formula comes before another derived field, so it may read a value derived after it.
    pub(crate) forward_formulas: bool,
}

impl TableSchema {
    /// The schema of a table's live fields, in order, each with its object id (`None`: a field
    /// that names no object, whose cells are not read).
    pub(crate) fn new(rows: Vec<(Field, Option<String>)>) -> Self {
        let mut fields = Vec::with_capacity(rows.len());
        let mut stored = HashMap::new();
        let mut stored_by_name = Vec::new();
        for (field, kdm) in rows {
            if !is_computed(&field.field_type)
                && let Some(kdm) = kdm
            {
                stored.insert(kdm, field.name.clone());
                stored_by_name.push((field.name.clone(), field.id));
            }
            fields.push(field);
        }
        stored_by_name.sort();
        let forward_formulas = fields
            .iter()
            .position(|field| field.field_type == "formula")
            .is_some_and(|first| fields.iter().skip(first).any(|field| is_derived_type(&field.field_type)));
        Self { fields, stored, stored_by_name, forward_formulas }
    }
}

/// A record's stored cells by field name: the cells of `schema`'s stored fields, in the record's
/// cell order (by field object id), as plain values ([`cells::decode`]).
pub(crate) fn stored_values(replica: &Replica, schema: &TableSchema, record: &ObjectId) -> Result<Map<String, Value>> {
    let mut values = Map::new();
    let Ok(cells) = replica.map_entries(record, "cells") else {
        return Ok(values);
    };
    for (key, value) in cells {
        if let Some(name) = schema.stored.get(&key) {
            values.insert(name.clone(), cells::decode(replica, &value));
        }
    }
    Ok(values)
}

pub(crate) fn is_derived_type(field_type: &str) -> bool {
    matches!(field_type, "formula" | "lookup" | "rollup" | "link_to_record")
}

/// A `Link` object's ends.
pub(crate) fn read_link(replica: &Replica, id: &ObjectId) -> Result<LinkData> {
    let end = |name: &str| -> Result<ObjectId> { Ok(ObjectId::from_string(replica.get(id, name)?.as_str().unwrap_or_default())) };
    Ok(LinkData { id: id.clone(), from: end("from")?, field: end("field")?, to: end("to")? })
}

/// A view's registers and column layout; widths and visibility keyed by field object id.
pub(crate) struct ViewData {
    pub(crate) title: String,
    pub(crate) view_type: String,
    pub(crate) locked: bool,
    pub(crate) config: Value,
    pub(crate) widths: HashMap<String, i64>,
    pub(crate) hidden: HashMap<String, bool>,
}

/// Reads one view without building the document's record index (as
/// [`crate::kdm::read::ModelView::view`] does).
pub(crate) fn read_view(replica: &Replica, id: &ObjectId) -> Result<ViewData> {
    let text = |field: &str| -> Result<String> { Ok(replica.get(id, field)?.as_str().unwrap_or_default().to_owned()) };
    Ok(ViewData {
        title: text("title")?,
        view_type: text("type")?,
        locked: replica.get(id, "locked")? == Value::Bool(true),
        config: view_store::assemble(replica, id)?,
        widths: replica.map_entries(id, "widths")?.into_iter().filter_map(|(key, value)| Some((key, value.as_i64()?))).collect(),
        hidden: replica.map_entries(id, view_store::HIDDEN_FIELDS)?.into_iter().map(|(key, _)| (key, true)).collect(),
    })
}

/// The items of a list naming existing objects, first occurrence only, as readers see them.
pub(crate) fn live(replica: &Replica, id: &ObjectId, field: &str) -> Result<Vec<ObjectId>> {
    let mut seen = HashSet::new();
    Ok(replica.list(id, field)?.into_iter().filter(|item| replica.exists(item) && seen.insert(item.clone())).collect())
}

/// A JSON document column: `null` is `{}`.
pub(crate) fn json_text(value: &Value) -> String {
    if value.is_null() { "{}".to_owned() } else { value.to_string() }
}

/// Refuses a replica whose base lists two live tables of one name, or a table that lists two
/// live fields of one name: the API addresses tables and fields by name, the model and its repair
/// keep names unique, and a replica that breaks this was not repaired. `base` is the base the
/// index knows (else the replica's first). [`TableFileError::Invalid`], starting
/// `unrepaired replica: duplicate table name` or `... duplicate field name`.
pub(crate) fn check_unique_names(replica: &Replica, base: Option<&ObjectId>) -> Result<()> {
    let base = match base.filter(|base| replica.object_type(base).is_ok_and(|ty| ty == BASE)) {
        Some(base) => base.clone(),
        None => match replica.objects_of_type(BASE).into_iter().next() {
            Some(base) => base,
            None => return Ok(()),
        },
    };
    let name = |id: &ObjectId| -> Result<String> { Ok(replica.get(id, "name")?.as_str().unwrap_or_default().to_owned()) };
    let tables = live(replica, &base, "tables")?;
    let mut table_names = HashSet::new();
    for table in &tables {
        let table_name = name(table)?;
        if !table_names.insert(table_name.clone()) {
            return Err(unrepaired(&format!("duplicate table name `{table_name}`")));
        }
        let mut field_names = HashSet::new();
        for field in live(replica, table, "fields")? {
            let field_name = name(&field)?;
            if !field_names.insert(field_name.clone()) {
                return Err(unrepaired(&format!("duplicate field name `{field_name}` in table `{table_name}`")));
            }
        }
    }
    Ok(())
}

fn unrepaired(what: &str) -> TableFileError {
    TableFileError::invalid(format!("unrepaired replica: {what}; repair the replica before applying it"))
}
