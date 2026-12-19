//! [`Index::build`]: the index of a KDM state, as the document's open gives it.
//!
//! Tables, fields, views and records get their ids in creation order ([`super::order`]) (an
//! object two tables list belongs to the first; a record two tables list ends in the later one,
//! keeping its id); links get theirs by `(from record, field)` in object id order, each group in
//! link order. Positions count from 1 along each list. Derived values are computed by the same
//! code as an applied write's ([`derive::propagate`]), every record seeded. It answers what
//! applying the whole KDM state to an empty index answers ([`Index::applied`]), which
//! `tests/index_build.rs` checks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use kition_kdm::{KdmState, ObjectId};
use serde_json::{Map, Value};

use super::Index;
use super::graph::{self as derive, DeriveHost, Seed};
use super::objects::{self, TableSchema};
use super::rows::{FieldRow, LinkRow, RecordRow, TableRow, ViewRow};
use crate::computed::{DeriveSource, LinkTarget};
use crate::kdm::options::options_from_kdm;
use crate::kdm::read::{LinkData, ModelView};
use crate::kdm::times;
use crate::source::Field;
use crate::{Result, json};

impl Index {
    /// The index of `kdm_state` (see the module documentation of [`super`]). Refuses a KDM state with
    /// two live tables, or two live fields of a table, of one name (`unrepaired kdm_state: ...`).
    pub fn build(kdm_state: &KdmState) -> Result<Index> {
        objects::check_unique_names(kdm_state, None)?;
        let mut builder = Builder { kdm_state, view: ModelView::new(kdm_state), index: Index::default(), schemas: HashMap::new() };
        builder.structure()?;
        builder.derive()?;
        let mut index = builder.index;
        index.document_id = kdm_state.doc_id().to_string();
        index.kept_base.clone_from(&index.base);
        index.dashboards = Some(Index::dashboards_of(kdm_state, index.base.as_ref())?);
        index.init_view_states(kdm_state)?;
        index.next_link = index.next_link.max(1);
        Ok(index)
    }

    /// The index applying the whole KDM state to an empty index gives ([`Index::apply_all`]), its
    /// ids given in creation order first as [`Index::build`] gives them: what `build` must equal,
    /// by another way.
    pub fn applied(kdm_state: &KdmState) -> Result<Index> {
        let mut index = Index::default();
        super::order::assign_creation_ids(&mut index, kdm_state)?;
        index.document_id = kdm_state.doc_id().to_string();
        index.apply_all(kdm_state)?;
        Ok(index)
    }
}

struct Builder<'r> {
    kdm_state: &'r KdmState,
    view: ModelView<'r>,
    index: Index,
    schemas: HashMap<i64, Rc<TableSchema>>,
}

/// A 1-based position from a 0-based index.
fn position(at: usize) -> i64 {
    i64::try_from(at).map_or(i64::MAX, |at| at + 1)
}

/// The items of a list naming existing objects, first occurrence only, as readers see them.
fn live(kdm_state: &KdmState, id: &ObjectId, field: &str) -> Result<Vec<ObjectId>> {
    let mut seen = HashSet::new();
    Ok(kdm_state.list(id, field)?.into_iter().filter(|item| kdm_state.exists(item) && seen.insert(item.clone())).collect())
}

/// A JSON document column: `null` is `{}`.
fn json_text(value: &Value) -> String {
    if value.is_null() { "{}".to_owned() } else { value.to_string() }
}

impl Builder<'_> {
    fn structure(&mut self) -> Result<()> {
        let kdm_state = self.kdm_state;
        self.index.base = self.view.base();
        super::order::assign_creation_ids(&mut self.index, kdm_state)?;
        let tables = match &self.index.base {
            Some(base) => live(kdm_state, base, "tables")?,
            None => Vec::new(),
        };
        // The tables sorted by object id: the order rows are reconciled in.
        let mut reconciled: Vec<ObjectId> = tables.clone();
        reconciled.sort();
        let document_id = kdm_state.doc_id().to_string();

        // Tables.
        for (at, table) in tables.iter().enumerate() {
            let data = self.view.table(table)?;
            let id = self.index.table_ids.assign(table);
            self.index.tables.insert(
                id,
                TableRow {
                    id,
                    object: table.clone(),
                    name: data.name,
                    title: data.title,
                    description: data.description,
                    meta_json: json_text(&data.meta),
                    primary_field: None,
                    position: position(at),
                    times: times::of(kdm_state, table)?,
                },
            );
            self.index.table_order.push(id);
        }
        let table_id = |index: &Index, table: &ObjectId| index.table_ids.id(table).unwrap_or_default();

        // Fields: each belongs to the first table listing it.
        let mut listed_fields: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        let mut owned: Vec<(ObjectId, i64)> = Vec::new();
        let mut owner: HashSet<ObjectId> = HashSet::new();
        for table in &tables {
            let fields = live(kdm_state, table, "fields")?;
            for field in &fields {
                if owner.insert(field.clone()) {
                    owned.push((field.clone(), table_id(&self.index, table)));
                }
            }
            listed_fields.insert(table.clone(), fields);
        }
        let mut field_data = Vec::with_capacity(owned.len());
        for (field, _) in &owned {
            self.index.field_ids.assign(field);
            field_data.push(self.view.field(field)?);
        }
        for ((field, table), data) in owned.iter().zip(field_data) {
            let id = self.index.field_ids.id(field).unwrap_or_default();
            let times = times::of(kdm_state, field)?;
            let options = options_from_kdm(&data.options, |object| self.index.table_ids.id(object).or_else(|| self.index.field_ids.id(object)));
            let options_json = json_text(&options);
            let meta_json = json_text(&data.meta);
            let row = FieldRow {
                object: field.clone(),
                field: Field {
                    id,
                    document_id: document_id.clone(),
                    table_id: *table,
                    name: data.name,
                    title: data.title,
                    field_type: data.field_type,
                    required: data.required,
                    readonly: data.readonly,
                    options: json::object(&options_json),
                    formula: data.formula,
                    ai_prompt: data.ai_prompt,
                    meta: json::object(&meta_json),
                    created_at: times.created_at,
                    updated_at: times.updated_at,
                    ..Field::default()
                },
                options_json,
                meta_json,
            };
            self.index.fields.insert(id, row);
        }
        for table in &reconciled {
            for (at, field) in listed_fields.get(table).into_iter().flatten().enumerate() {
                if let Some(row) = self.index.field_ids.id(field).and_then(|id| self.index.fields.get_mut(&id)) {
                    row.field.order = position(at);
                }
            }
        }
        let mut table_fields: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for row in self.index.fields.values() {
            table_fields.entry(row.field.table_id).or_default().push((row.field.order, row.field.id));
        }
        self.index.table_fields = sorted_ids(table_fields);

        // Primary fields.
        for table in &tables {
            let id = table_id(&self.index, table);
            let primary = self.view.table(table)?.primary_field.and_then(|field| self.index.field_ids.id(&field));
            if let Some(row) = self.index.tables.get_mut(&id) {
                row.primary_field = primary;
            }
            for field in self.index.table_fields.get(&id).into_iter().flatten() {
                if let Some(row) = self.index.fields.get_mut(field) {
                    row.field.is_primary = primary == Some(*field);
                }
            }
        }

        // Views: each belongs to the first table listing it.
        let mut listed_views: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        let mut owner: HashSet<ObjectId> = HashSet::new();
        for table in &tables {
            let views = live(kdm_state, table, "views")?;
            let owner_id = table_id(&self.index, table);
            for view in &views {
                if !owner.insert(view.clone()) {
                    continue;
                }
                let text = |field: &str| -> Result<String> { Ok(kdm_state.get(view, field)?.as_str().unwrap_or_default().to_owned()) };
                let (title, view_type) = (text("title")?, text("kind")?);
                let locked = kdm_state.get(view, "locked")? == Value::Bool(true);
                let times = times::of(kdm_state, view)?;
                let id = self.index.view_ids.assign(view);
                self.index.views.insert(id, ViewRow { id, object: view.clone(), table: owner_id, title, view_type, locked, position: 0, times });
            }
            listed_views.insert(table.clone(), views);
        }
        for table in &reconciled {
            for (at, view) in listed_views.get(table).into_iter().flatten().enumerate() {
                if let Some(row) = self.index.view_ids.id(view).and_then(|id| self.index.views.get_mut(&id)) {
                    row.position = position(at);
                }
            }
        }
        let mut table_views: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for row in self.index.views.values() {
            table_views.entry(row.table).or_default().push((row.position, row.id));
        }
        self.index.table_views = sorted_ids(table_views);

        // Records, table by table in object id order.
        for table in &reconciled {
            let table_id = table_id(&self.index, table);
            let schema = self.derive_schema(table_id)?;
            for (at, record) in live(kdm_state, table, "records")?.iter().enumerate() {
                let values = Value::Object(objects::stored_values(kdm_state, &schema, record)?).to_string();
                let times = times::of(kdm_state, record)?;
                let created_by = kdm_state.get(record, "createdBy")?.as_str().unwrap_or_default().to_owned();
                let id = self.index.record_ids.assign(record);
                let row = RecordRow {
                    id,
                    key: record.clone(),
                    table: table_id,
                    position: position(at),
                    created_at: times.created_at,
                    updated_at: times.updated_at,
                    created_by,
                    values,
                };
                let slot = usize::try_from(id - 1).unwrap_or(usize::MAX);
                if self.index.records.len() <= slot {
                    self.index.records.resize(slot + 1, None);
                }
                if let Some(entry) = self.index.records.get_mut(slot) {
                    *entry = Some(row);
                }
            }
        }
        let mut table_records: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for row in self.index.records.iter().flatten() {
            table_records.entry(row.table).or_default().push((row.position, row.id));
        }
        self.index.table_records = sorted_ids(table_records);

        // Links readers show, by `(from record, field)` in object id order.
        let mut groups: BTreeMap<(ObjectId, ObjectId), Vec<LinkData>> = BTreeMap::new();
        for link in self.view.links()? {
            groups.entry((link.from.clone(), link.field.clone())).or_default().push(link);
        }
        for ((from, field), links) in groups {
            let Some(from) = self.index.record_ids.id(&from).and_then(|id| self.index.record(id)).map(|row| (row.id, row.table)) else {
                continue;
            };
            let Some(field) = self.index.field_ids.id(&field) else {
                continue;
            };
            for link in links {
                let Some(to) = self.index.record_ids.id(&link.to).and_then(|id| self.index.record(id)).map(|row| (row.id, row.table)) else {
                    continue;
                };
                let id = self.index.take_link_id();
                self.index.insert_link(LinkRow { id, object: link.id, from_table: from.1, from: from.0, field, to_table: to.1, to: to.0 });
            }
        }
        Ok(())
    }

    /// Every record's derived values, in dependency order, and the field dependency graph.
    fn derive(&mut self) -> Result<()> {
        let graph = derive::graph(self)?;
        let cycles = if graph.has_cycles() { derive::cycles(self, &graph)? } else { HashMap::new() };
        let seeds: HashMap<i64, Vec<Seed>> = self.index.records.iter().flatten().map(|row| (row.id, vec![Seed::All])).collect();
        derive::propagate(self, &graph, &cycles, seeds)?;
        self.index.cycle_labels = derive::cycle_labels(&cycles);
        self.index.deps = graph;
        Ok(())
    }
}

/// Ids by table, each list sorted by `(position, id)`.
fn sorted_ids(by_table: HashMap<i64, Vec<(i64, i64)>>) -> HashMap<i64, Vec<i64>> {
    by_table
        .into_iter()
        .map(|(table, mut rows)| {
            rows.sort_unstable();
            (table, rows.into_iter().map(|(_, id)| id).collect())
        })
        .collect()
}

impl DeriveSource for Builder<'_> {
    fn derive_field(&self, field_id: i64) -> Result<Option<Field>> {
        self.index.derive_field(field_id)
    }

    fn link_target(&self, field_id: i64) -> Result<LinkTarget> {
        self.index.link_target(field_id)
    }

    fn link_rows(&self, from_table: i64, from_record: i64, field_id: i64, target: i64) -> Result<Vec<(i64, String, String)>> {
        self.index.link_rows(from_table, from_record, field_id, target)
    }

    fn linked_values(&self, record: i64, link_field: i64, ordered: bool) -> Result<Vec<(i64, String)>> {
        self.index.linked_values(record, link_field, ordered)
    }
}

impl DeriveHost for Builder<'_> {
    fn live_tables(&self) -> Result<Vec<(i64, Option<i64>)>> {
        Ok(self.index.tables.values().map(|row| (row.id, row.primary_field)).collect())
    }

    fn derive_schema(&mut self, table: i64) -> Result<Rc<TableSchema>> {
        if let Some(schema) = self.schemas.get(&table) {
            return Ok(Rc::clone(schema));
        }
        let rows = self.index.fields(table).map(|row| (row.field.clone(), Some(row.object.to_string()))).collect();
        let schema = Rc::new(TableSchema::new(rows));
        self.schemas.insert(table, Rc::clone(&schema));
        Ok(schema)
    }

    fn table_records(&self, table: i64) -> Result<Vec<i64>> {
        let mut ids: Vec<i64> = self.index.table_records.get(&table).cloned().unwrap_or_default();
        ids.sort_unstable();
        Ok(ids)
    }

    fn record_row(&self, id: i64) -> Result<Option<(i64, String)>> {
        Ok(self.index.record(id).map(|row| (row.table, row.key.to_string())))
    }

    fn linkers(&self, table: i64, record: i64) -> Result<Vec<(i64, i64)>> {
        Ok(self.index.links_to(record).filter(|link| link.to_table == table).map(|link| (link.from, link.field)).collect())
    }

    fn field_links(&self, field: i64) -> Result<Vec<(i64, i64)>> {
        Ok(self.index.links.values().filter(|link| link.field == field).map(|link| (link.from, link.to)).collect())
    }

    fn begin_compute(&mut self, id: i64) -> Result<Option<String>> {
        Ok(self.index.record(id).map(|row| row.values.clone()))
    }

    fn record_stored_values(&self, schema: &TableSchema, key: &str) -> Result<Map<String, Value>> {
        objects::stored_values(self.kdm_state, schema, &ObjectId::from_string(key.to_owned()))
    }

    fn store_derived(&mut self, id: i64, _table: i64, _key: &str, _current: String, values: Map<String, Value>) -> Result<HashSet<String>> {
        // Every record is new to the index: what it reads as changed is everything, as an
        // applied write reads a record it created. Nothing changed keeps the values it holds.
        let changed = derive::changed_names(&Map::new(), &values);
        if !changed.is_empty()
            && let Some(row) = self.index.record_mut(id)
        {
            row.values = Value::Object(values).to_string();
        }
        Ok(changed)
    }
}
