//! What the index reads of the KDM state's objects, and what a write applied to it reports
//! ([`TableChange`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kition_kdm::{KdmState, ObjectId};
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

impl TableChange {
    /// What `writes` changed, made one after the other, as one change: a record is deleted when the
    /// last write that touched it deleted it, else upserted. `None` for no writes.
    pub(crate) fn of_writes(writes: Vec<TableChange>) -> Option<TableChange> {
        if writes.len() < 2 {
            return writes.into_iter().next();
        }
        let (mut tables, mut schema, mut views, mut reordered) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        // Whether each record touched is there after the writes.
        let mut records: BTreeMap<(i64, String), bool> = BTreeMap::new();
        let mut dashboards = false;
        for write in writes {
            tables.extend(write.tables);
            schema.extend(write.schema);
            views.extend(write.views);
            reordered.extend(write.records_reordered);
            records.extend(write.records_upserted.into_iter().map(|record| (record, true)));
            records.extend(write.records_deleted.into_iter().map(|record| (record, false)));
            dashboards |= write.dashboards;
        }
        let (mut records_upserted, mut records_deleted) = (Vec::new(), Vec::new());
        for (record, there) in records {
            if there { records_upserted.push(record) } else { records_deleted.push(record) }
        }
        Some(TableChange {
            tables: tables.into_iter().collect(),
            schema: schema.into_iter().collect(),
            views: views.into_iter().collect(),
            records_upserted,
            records_deleted,
            records_reordered: reordered.into_iter().collect(),
            dashboards,
        })
    }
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
pub(crate) fn stored_values(kdm_state: &KdmState, schema: &TableSchema, record: &ObjectId) -> Result<Map<String, Value>> {
    let mut values = Map::new();
    let Ok(cells) = kdm_state.map_entries(record, "values") else {
        return Ok(values);
    };
    for (key, value) in cells {
        if let Some(name) = schema.stored.get(&key) {
            values.insert(name.clone(), cells::decode(kdm_state, &value));
        }
    }
    Ok(values)
}

pub(crate) fn is_derived_type(field_type: &str) -> bool {
    matches!(field_type, "formula" | "lookup" | "rollup" | "linkToRecord")
}

/// A `Link` object's ends.
pub(crate) fn read_link(kdm_state: &KdmState, id: &ObjectId) -> Result<LinkData> {
    let end = |name: &str| -> Result<ObjectId> { Ok(ObjectId::from_string(kdm_state.get(id, name)?.as_str().unwrap_or_default())) };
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
pub(crate) fn read_view(kdm_state: &KdmState, id: &ObjectId) -> Result<ViewData> {
    let text = |field: &str| -> Result<String> { Ok(kdm_state.get(id, field)?.as_str().unwrap_or_default().to_owned()) };
    Ok(ViewData {
        title: text("title")?,
        view_type: text("kind")?,
        locked: kdm_state.get(id, "locked")? == Value::Bool(true),
        config: view_store::assemble(kdm_state, id)?,
        widths: kdm_state.map_entries(id, "widths")?.into_iter().filter_map(|(key, value)| Some((key, value.as_i64()?))).collect(),
        hidden: kdm_state.map_entries(id, view_store::HIDDEN_FIELDS)?.into_iter().map(|(key, _)| (key, true)).collect(),
    })
}

/// The items of a list naming existing objects, first occurrence only, as readers see them.
pub(crate) fn live(kdm_state: &KdmState, id: &ObjectId, field: &str) -> Result<Vec<ObjectId>> {
    let mut seen = HashSet::new();
    Ok(kdm_state.list(id, field)?.into_iter().filter(|item| kdm_state.exists(item) && seen.insert(item.clone())).collect())
}

/// A JSON document column: `null` is `{}`.
pub(crate) fn json_text(value: &Value) -> String {
    if value.is_null() { "{}".to_owned() } else { value.to_string() }
}

/// Refuses a KDM state whose base lists two live tables of one name, or a table that lists two
/// live fields of one name: the API addresses tables and fields by name, the model and its repair
/// keep names unique, and a KDM state that breaks this was not repaired. `base` is the base the
/// index knows (else the KDM state's first). [`TableFileError::Invalid`], starting
/// `unrepaired kdm_state: duplicate table name` or `... duplicate field name`.
pub(crate) fn check_unique_names(kdm_state: &KdmState, base: Option<&ObjectId>) -> Result<()> {
    let base = match base.filter(|base| kdm_state.object_type(base).is_ok_and(|ty| ty == BASE)) {
        Some(base) => base.clone(),
        None => match kdm_state.objects_of_type(BASE).into_iter().next() {
            Some(base) => base,
            None => return Ok(()),
        },
    };
    let name = |id: &ObjectId| -> Result<String> { Ok(kdm_state.get(id, "name")?.as_str().unwrap_or_default().to_owned()) };
    let tables = live(kdm_state, &base, "tables")?;
    let mut table_names = HashSet::new();
    for table in &tables {
        let table_name = name(table)?;
        if !table_names.insert(table_name.clone()) {
            return Err(unrepaired(&format!("duplicate table name `{table_name}`")));
        }
        let mut field_names = HashSet::new();
        for field in live(kdm_state, table, "fields")? {
            let field_name = name(&field)?;
            if !field_names.insert(field_name.clone()) {
                return Err(unrepaired(&format!("duplicate field name `{field_name}` in table `{table_name}`")));
            }
        }
    }
    Ok(())
}

fn unrepaired(what: &str) -> TableFileError {
    TableFileError::invalid(format!("unrepaired KDM state: {what}; repair the KDM state before applying it"))
}
