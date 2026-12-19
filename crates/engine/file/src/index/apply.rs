//! [`Index::apply`]: the index kept current after a write, from what the write changed.
//!
//! It touches only what the changes name. The changed objects are classified (an object that is
//! gone is found by its live row), then come the base and its dashboards, tables, fields, primary
//! fields, views, records, links, and last the derived values of the records whose inputs
//! changed.
//!
//! - Ids: an object keeps the id it was given ([`super::IdMap`]); a deleted one gets it back
//!   when it returns (plan D7); a new one takes the next. A link's row is dropped when readers
//!   stop showing the link and a link shown again gets a new id.
//! - Positions keep their gaps ([`place`]): a delete renumbers nothing, and an insert or a move
//!   renumbers only the rows whose position must change.
//! - Deleting a table deletes its fields, views and records; their ids stay with their objects.
//! - Record history: [`Index::apply_with_history`] answers the record changes of the write, in
//!   order (deletions, then each created record's stored cells, then each stored cell that
//!   changed, by field name), for the session to keep ([`crate::session::Session`]). Applying
//!   everything answers none.
//! - A table whose own registers changed (a rename) has its record list compared with the
//!   index's before it is reconciled: an unchanged list costs one pass over it, nothing else.
//!
//! [`Index::apply_all`] applies the whole KDM state: rows that stay keep their ids.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use kition_kdm::{Changes, KdmState, ObjectId};
use serde_json::{Map, Value};

use super::graph::{self as derive, DeriveHost, Seed};
use super::objects::{self, TableChange, TableSchema, is_derived_type, json_text, live, read_link, read_view};
use super::positions::place;
use super::rows::{FieldRow, LinkRow, RecordRow, TableRow, ViewRow};
use super::{Index, ViewState};
use crate::computed::{DeriveSource, LinkTarget, formula_references};
use crate::history::HistoryAction;
use crate::kdm::cells;
use crate::kdm::model::{BASE, CELL_TEXT, CHOICE, DASHBOARD, FIELD, LINK, RECORD, TABLE, VIEW, is_computed};
use crate::kdm::options::options_from_kdm;
use crate::kdm::read::{LinkData, ModelView};
use crate::kdm::times;
use crate::kdm::view_refs;
use crate::session::RecordEvent;
use crate::source::Field;
use crate::{Result, json};

impl Index {
    /// Applies what a write changed (`changed`, as [`KdmState::take_changes`] reported it) to the
    /// index; answers what changed. See the module documentation.
    pub fn apply(&mut self, kdm_state: &KdmState, changed: &Changes) -> Result<TableChange> {
        self.check_names(kdm_state, changed)?;
        let mut apply = Apply::new(self, kdm_state, false);
        apply.changes = Some(changed);
        let plan = apply.classify(changed.objects())?;
        apply.run_counted(plan)?;
        Ok(apply.out.finish())
    }

    /// [`Index::apply`], also answering the record changes of the write, for the session's record
    /// history (see the module documentation).
    pub fn apply_with_history(&mut self, kdm_state: &KdmState, changed: &Changes) -> Result<(TableChange, Vec<RecordEvent>)> {
        self.check_names(kdm_state, changed)?;
        let mut apply = Apply::new(self, kdm_state, false);
        apply.changes = Some(changed);
        apply.history = Some(Vec::new());
        let plan = apply.classify(changed.objects())?;
        apply.run_counted(plan)?;
        let events = apply.history.take().unwrap_or_default();
        Ok((apply.out.finish(), events))
    }

    /// Applies the whole KDM state: afterwards the index holds what applying every change from an
    /// empty index would, with the ids of objects it already had kept.
    pub fn apply_all(&mut self, kdm_state: &KdmState) -> Result<TableChange> {
        objects::check_unique_names(kdm_state, self.base.as_ref())?;
        let mut apply = Apply::new(self, kdm_state, true);
        apply.run_counted(Plan { full: true, base: true, dashboards: true, ..Plan::default() })?;
        Ok(apply.out.finish())
    }

    /// Refuses, before anything is applied, a write that leaves two live tables or two live
    /// fields of a table with one name ([`objects::check_unique_names`]). A write that changed
    /// only records the index knows changes no name, and is not checked.
    fn check_names(&self, kdm_state: &KdmState, changed: &Changes) -> Result<()> {
        if changed.objects().iter().all(|id| self.record_ids.id(id).is_some()) {
            return Ok(());
        }
        objects::check_unique_names(kdm_state, self.base.as_ref())
    }

    /// A change naming every live table, view and record, for a reader that must read
    /// everything again.
    pub fn everything(&self) -> TableChange {
        let tables: Vec<i64> = self.tables.keys().copied().collect();
        let mut records: Vec<(i64, String)> = self.records.iter().flatten().map(|row| (row.table, row.key.to_string())).collect();
        records.sort();
        TableChange {
            tables: tables.clone(),
            schema: tables.clone(),
            views: self.views.keys().copied().collect(),
            records_upserted: records,
            records_deleted: Vec::new(),
            records_reordered: tables,
            dashboards: true,
        }
    }

    /// The id of a live table.
    fn live_table(&self, table: &ObjectId) -> Option<i64> {
        self.table_ids.id(table).filter(|id| self.tables.contains_key(id))
    }

    /// The id of a live field.
    fn live_field(&self, field: &ObjectId) -> Option<i64> {
        self.field_ids.id(field).filter(|id| self.fields.contains_key(id))
    }

    fn live_view(&self, view: &ObjectId) -> Option<i64> {
        self.view_ids.id(view).filter(|id| self.views.contains_key(id))
    }

    /// The id and table of a live record.
    fn live_record(&self, record: &ObjectId) -> Option<(i64, i64)> {
        self.record_ids.id(record).and_then(|id| self.record(id)).map(|row| (row.id, row.table))
    }

    /// The id a new link row gets.
    pub(super) fn take_link_id(&mut self) -> i64 {
        self.next_link = self.next_link.max(1);
        let id = self.next_link;
        self.next_link += 1;
        id
    }

    /// Adds a link row.
    pub(super) fn insert_link(&mut self, row: LinkRow) {
        self.links_from.entry((row.from, row.field)).or_default().push(row.id);
        self.links_to.entry(row.to).or_default().push(row.id);
        self.link_rows.insert(row.object.clone(), row.id);
        self.links.insert(row.id, row);
    }

    /// Drops a link row; answers it.
    fn remove_link(&mut self, id: i64) -> Option<LinkRow> {
        let row = self.links.remove(&id)?;
        if let Some(ids) = self.links_from.get_mut(&(row.from, row.field)) {
            ids.retain(|link| *link != id);
            if ids.is_empty() {
                self.links_from.remove(&(row.from, row.field));
            }
        }
        if let Some(ids) = self.links_to.get_mut(&row.to) {
            ids.retain(|link| *link != id);
            if ids.is_empty() {
                self.links_to.remove(&row.to);
            }
        }
        if self.link_rows.get(&row.object) == Some(&id) {
            self.link_rows.remove(&row.object);
        }
        Some(row)
    }

    /// Puts a record row in its slot.
    pub(super) fn put_record(&mut self, row: RecordRow) {
        self.cells.get_mut().forget(row.id);
        self.gone_record_tables.remove(&row.id);
        let Ok(slot) = usize::try_from(row.id - 1) else {
            return;
        };
        if self.records.len() <= slot {
            self.records.resize(slot + 1, None);
        }
        if let Some(entry) = self.records.get_mut(slot) {
            *entry = Some(row);
        }
    }

    /// Whether `listed` (a table's list of records as the KDM state holds it) is the table's list of
    /// live records in the index, in order, with positions that already increase from 1: then
    /// reconciling the table's records keeps every row as it is.
    fn lists_records(&self, table: i64, listed: &[ObjectId]) -> bool {
        let ids: &[i64] = self.table_records.get(&table).map_or(&[], Vec::as_slice);
        if ids.len() != listed.len() {
            return false;
        }
        let mut previous = 0;
        for (id, key) in ids.iter().zip(listed) {
            let Some(row) = self.record(*id) else {
                return false;
            };
            if row.table != table || row.key != *key || row.position <= previous {
                return false;
            }
            previous = row.position;
        }
        true
    }

    /// Takes a record row out of its slot.
    fn take_record(&mut self, id: i64) -> Option<RecordRow> {
        self.cells.get_mut().forget(id);
        let row = usize::try_from(id).ok().and_then(|id| id.checked_sub(1)).and_then(|at| self.records.get_mut(at)).and_then(Option::take)?;
        self.gone_record_tables.insert(id, row.table);
        Some(row)
    }

    /// A view configuration with its fields by name and id, as the API's form holds it: a field
    /// that is gone keeps the name of its last row.
    fn relational_config(&self, config: &Value) -> Value {
        let describe = |object: &ObjectId| -> view_refs::Described {
            let id = self.field_ids.id(object)?;
            let name = match self.fields.get(&id) {
                Some(row) => row.field.name.clone(),
                None => self.gone_field_names.get(&id)?.clone(),
            };
            Some((name, Some(id)))
        };
        view_refs::config_from_kdm(config, &describe)
    }

    /// Applies a live view's configuration and column layout (`data`, the view of the table whose
    /// listed fields are `fields`) to its state; answers whether either changed.
    fn apply_view_state(&mut self, id: i64, data: &objects::ViewData, fields: &[ObjectId], fresh: bool) -> bool {
        let config = json_text(&self.relational_config(&data.config));
        let previous = self.view_state.get(&id).cloned().unwrap_or_default();
        let listed: HashSet<&str> = fields.iter().map(ObjectId::as_str).collect();
        let mut keys: BTreeSet<String> = data.widths.keys().cloned().collect();
        keys.extend(data.hidden.keys().cloned());
        let field_layout = data.config.get("fieldLayout").and_then(Value::as_object);
        keys.extend(field_layout.into_iter().flat_map(|layout| layout.keys()).cloned());
        // A removed map key (an undo too) resets its column.
        keys.extend(previous.layout.keys().filter_map(|field| self.field_ids.object(*field)).map(ObjectId::to_string));
        let mut layout = previous.layout.clone();
        let mut changed = false;
        for key in keys {
            if !listed.contains(key.as_str()) {
                continue;
            }
            let Some(field_id) = self.live_field(&ObjectId::from_string(key.clone())) else {
                continue;
            };
            let place = field_layout.and_then(|layout| layout.get(key.as_str()));
            let column = (
                !data.hidden.get(&key).copied().unwrap_or(false),
                data.widths.get(&key).copied().unwrap_or(180),
                place.and_then(|value| value["position"].as_i64()).unwrap_or_default(),
                place.and_then(|value| value["frozen"].as_bool()).unwrap_or_default(),
            );
            if layout.get(&field_id) != Some(&column) {
                layout.insert(field_id, column);
                changed = true;
            }
        }
        let config_changed = previous.config != config;
        self.view_state.insert(id, ViewState { config, layout });
        changed || (config_changed && !fresh)
    }

    /// Every live view's state, as applying the whole KDM state gives it.
    pub(super) fn init_view_states(&mut self, kdm_state: &KdmState) -> Result<()> {
        let Some(base) = self.base.clone() else {
            return Ok(());
        };
        for table in live(kdm_state, &base, "tables")? {
            let Some(table_id) = self.live_table(&table) else {
                continue;
            };
            let fields = live(kdm_state, &table, "fields")?;
            for view in live(kdm_state, &table, "views")? {
                let Some(id) = self.live_view(&view).filter(|id| self.views.get(id).is_some_and(|row| row.table == table_id)) else {
                    continue;
                };
                if self.view_state.contains_key(&id) {
                    continue;
                }
                let data = read_view(kdm_state, &view)?;
                self.apply_view_state(id, &data, &fields, true);
            }
        }
        Ok(())
    }

    /// The base's dashboards as the index remembers them.
    pub(super) fn dashboards_of(kdm_state: &KdmState, base: Option<&ObjectId>) -> Result<String> {
        let listed: Vec<String> = match base {
            Some(base) => live(kdm_state, base, "dashboards")?.into_iter().map(|id| id.to_string()).collect(),
            None => Vec::new(),
        };
        Ok(serde_json::to_string(&listed)?)
    }

    /// Re-sorts the lists of fields and views of every live table, and the tables, by position.
    fn sort_structure(&mut self) {
        let mut tables: Vec<(i64, i64)> = self.tables.values().map(|row| (row.position, row.id)).collect();
        tables.sort_unstable();
        self.table_order = tables.into_iter().map(|(_, id)| id).collect();
        let mut fields: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for row in self.fields.values() {
            fields.entry(row.field.table_id).or_default().push((row.field.order, row.field.id));
        }
        self.table_fields = sorted(fields);
        let mut views: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
        for row in self.views.values() {
            views.entry(row.table).or_default().push((row.position, row.id));
        }
        self.table_views = sorted(views);
    }

    /// Re-sorts the record lists of `tables` by position. A table's records are those of its
    /// list before and those `added` (records an apply put in a table, created, revived or moved),
    /// which are all a table can have gained: only the tables named are read.
    fn sort_records(&mut self, tables: &BTreeSet<i64>, added: &HashSet<i64>) {
        for table in tables {
            let table = *table;
            let fresh: HashSet<i64> = added.iter().copied().filter(|id| self.record(*id).is_some_and(|row| row.table == table)).collect();
            let mut rows: Vec<(i64, i64)> = self
                .table_records
                .get(&table)
                .into_iter()
                .flatten()
                .filter(|id| !fresh.contains(*id))
                .chain(&fresh)
                .filter_map(|id| self.record(*id).filter(|row| row.table == table).map(|row| (row.position, row.id)))
                .collect();
            rows.sort_unstable();
            if rows.is_empty() {
                self.table_records.remove(&table);
            } else {
                self.table_records.insert(table, rows.into_iter().map(|(_, id)| id).collect());
            }
        }
    }
}

/// Ids by table, each list sorted by `(position, id)`.
fn sorted(by_table: HashMap<i64, Vec<(i64, i64)>>) -> HashMap<i64, Vec<i64>> {
    by_table
        .into_iter()
        .map(|(table, mut rows)| {
            rows.sort_unstable();
            (table, rows.into_iter().map(|(_, id)| id).collect())
        })
        .collect()
}

#[derive(Default)]
struct Out {
    tables: BTreeSet<i64>,
    schema: BTreeSet<i64>,
    views: BTreeSet<i64>,
    upserted: Vec<(i64, String)>,
    deleted: BTreeSet<(i64, String)>,
    reordered: BTreeSet<i64>,
    dashboards: bool,
}

impl Out {
    fn finish(self) -> TableChange {
        let mut upserted = self.upserted;
        upserted.sort_unstable();
        upserted.dedup();
        TableChange {
            tables: self.tables.into_iter().collect(),
            schema: self.schema.into_iter().collect(),
            views: self.views.into_iter().collect(),
            records_upserted: upserted,
            records_deleted: self.deleted.into_iter().collect(),
            records_reordered: self.reordered.into_iter().collect(),
            dashboards: self.dashboards,
        }
    }
}

/// What to apply: changed objects by type, and the live rows of objects that are gone.
#[derive(Default)]
struct Plan {
    /// Everything: every table is reconciled and rows of missing objects are deleted.
    full: bool,
    base: bool,
    bases: Vec<ObjectId>,
    dashboards: bool,
    tables: BTreeSet<ObjectId>,
    fields: BTreeSet<ObjectId>,
    views: BTreeSet<ObjectId>,
    records: BTreeSet<ObjectId>,
    /// Records whose long texts changed.
    texts: BTreeSet<ObjectId>,
    links: BTreeSet<ObjectId>,
    gone_tables: Vec<i64>,
    gone_fields: Vec<i64>,
    gone_views: Vec<i64>,
    gone_records: Vec<i64>,
    gone_links: Vec<i64>,
}

/// A live field's values before it is applied, for telling what changed.
struct FieldBefore {
    table_id: i64,
    name: String,
    title: String,
    field_type: String,
    required: bool,
    readonly: bool,
    options_json: String,
    formula: String,
    ai_prompt: String,
    meta_json: String,
    times: times::Times,
}

impl FieldBefore {
    fn of(row: &FieldRow) -> Self {
        let f = &row.field;
        Self {
            table_id: f.table_id,
            name: f.name.clone(),
            title: f.title.clone(),
            field_type: f.field_type.clone(),
            required: f.required,
            readonly: f.readonly,
            options_json: row.options_json.clone(),
            formula: f.formula.clone(),
            ai_prompt: f.ai_prompt.clone(),
            meta_json: row.meta_json.clone(),
            times: times::Times { created_at: f.created_at, updated_at: f.updated_at },
        }
    }
}

struct Apply<'a> {
    kdm_state: &'a KdmState,
    index: &'a mut Index,
    changes: Option<&'a Changes>,
    /// Everything is applied (no write's changes): every record listed is recomputed.
    full: bool,
    document_id: String,
    out: Out,

    /// The base's live tables in order, and each one's live fields and views.
    tables: Vec<ObjectId>,
    table_fields: HashMap<ObjectId, Vec<ObjectId>>,
    table_views: HashMap<ObjectId, Vec<ObjectId>>,
    field_table: HashMap<ObjectId, ObjectId>,
    view_table: HashMap<ObjectId, ObjectId>,

    schemas: HashMap<i64, Rc<TableSchema>>,
    /// Tables whose lists of fields, views and records are reconciled.
    reconcile: BTreeSet<ObjectId>,
    /// Tables whose every record is recomputed.
    recompute_tables: BTreeSet<i64>,
    /// Fields that appeared, went, or changed in a way that affects values.
    fields_changed: HashSet<i64>,
    /// Tables whose primary field changed: records linking to them are recomputed.
    primary_changed: BTreeSet<i64>,
    /// Link fields whose options changed: their links are reconciled.
    link_fields: BTreeSet<ObjectId>,
    /// Records to recompute, with what may have changed in them.
    seeds: HashMap<i64, Vec<Seed>>,
    /// Records created or revived.
    created: HashSet<i64>,
    /// Tables whose record lists changed.
    record_lists: BTreeSet<i64>,
    /// Whether no live table has a derived field, once known.
    underived: Option<bool>,
    /// The record changes of the write, for the history, when asked for.
    history: Option<Vec<RecordEvent>>,
    /// How many record recomputations derivation ran.
    recomputed: u64,
}

thread_local! {
    static LAST_RECOMPUTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many record recomputations the last apply on this thread ran ([`Index::apply`],
/// [`Index::apply_with_history`], [`Index::apply_all`]). For tests and diagnostics.
#[doc(hidden)]
pub fn last_recompute_count() -> u64 {
    LAST_RECOMPUTES.with(std::cell::Cell::get)
}

impl<'a> Apply<'a> {
    fn new(index: &'a mut Index, kdm_state: &'a KdmState, full: bool) -> Self {
        Self {
            kdm_state,
            index,
            changes: None,
            full,
            document_id: kdm_state.doc_id().to_string(),
            out: Out::default(),
            tables: Vec::new(),
            table_fields: HashMap::new(),
            table_views: HashMap::new(),
            field_table: HashMap::new(),
            view_table: HashMap::new(),
            schemas: HashMap::new(),
            reconcile: BTreeSet::new(),
            recompute_tables: BTreeSet::new(),
            fields_changed: HashSet::new(),
            primary_changed: BTreeSet::new(),
            link_fields: BTreeSet::new(),
            seeds: HashMap::new(),
            created: HashSet::new(),
            record_lists: BTreeSet::new(),
            underived: None,
            history: None,
            recomputed: 0,
        }
    }

    /// [`Apply::run`], noting how many record recomputations it ran ([`last_recompute_count`]).
    fn run_counted(&mut self, plan: Plan) -> Result<()> {
        let outcome = self.run(plan);
        LAST_RECOMPUTES.with(|count| count.set(self.recomputed));
        outcome
    }

    fn seed(&mut self, record: i64, seed: Seed) {
        self.seeds.entry(record).or_default().push(seed);
    }

    /// A read view of the KDM state that knows the base.
    fn view(&self) -> ModelView<'a> {
        match &self.index.base {
            Some(base) => ModelView::with_base(self.kdm_state, base.clone()),
            None => ModelView::new(self.kdm_state),
        }
    }

    // -----------------------------------------------------------------------
    // Planning.

    fn classify(&self, changed: &BTreeSet<ObjectId>) -> Result<Plan> {
        let mut plan = Plan::default();
        for id in changed {
            // Only records have cells, and an object whose only changes are cells is still there.
            if self.written_cells(id).is_some() {
                plan.records.insert(id.clone());
                continue;
            }
            let Ok(ty) = self.kdm_state.object_type(id) else {
                self.classify_gone(id, &mut plan);
                continue;
            };
            match ty.as_str() {
                BASE => {
                    plan.base = true;
                    plan.bases.push(id.clone());
                }
                TABLE => {
                    plan.tables.insert(id.clone());
                }
                FIELD => {
                    plan.fields.insert(id.clone());
                }
                VIEW => {
                    plan.views.insert(id.clone());
                }
                RECORD => {
                    plan.records.insert(id.clone());
                }
                LINK => {
                    plan.links.insert(id.clone());
                }
                CHOICE => {
                    if let Some(field) = self.owner_of(id, FIELD, &["choices", "otherChoices"]) {
                        plan.fields.insert(field);
                    }
                }
                "Filter" | "Sort" | "Group" => {
                    if let Some(view) = self.owner_of(id, VIEW, &["filters", "sorts", "groups"]) {
                        plan.views.insert(view);
                    }
                }
                "Widget" | DASHBOARD => plan.dashboards = true,
                CELL_TEXT => {
                    if let Some(record) = self.kdm_state.get(id, "record")?.as_str() {
                        plan.records.insert(ObjectId::from_string(record));
                        plan.texts.insert(ObjectId::from_string(record));
                    }
                }
                _ => {}
            }
        }
        Ok(plan)
    }

    /// The object of type `ty` whose lists `lists` hold `item`.
    fn owner_of(&self, item: &ObjectId, ty: &str, lists: &[&str]) -> Option<ObjectId> {
        self.kdm_state
            .objects_of_type(ty)
            .into_iter()
            .find(|owner| lists.iter().any(|list| self.kdm_state.list(owner, list).is_ok_and(|items| items.contains(item))))
    }

    /// Finds the live row a deleted object had, if any.
    fn classify_gone(&self, id: &ObjectId, plan: &mut Plan) {
        let index = &*self.index;
        if let Some((row, _)) = index.live_record(id) {
            plan.gone_records.push(row);
        } else if let Some(row) = index.live_table(id) {
            plan.gone_tables.push(row);
        } else if let Some(row) = index.live_field(id) {
            plan.gone_fields.push(row);
        } else if let Some(row) = index.live_view(id) {
            plan.gone_views.push(row);
        } else if let Some(row) = index.link_rows.get(id) {
            plan.gone_links.push(*row);
        }
    }

    /// The cells written in `record` and their values now, when they are all that changed in it.
    fn written_cells(&self, record: &ObjectId) -> Option<&'a BTreeMap<String, Option<Value>>> {
        let fields = self.changes?.map_writes(record)?;
        match fields.get("values") {
            Some(keys) if fields.len() == 1 => Some(keys),
            _ => None,
        }
    }

    fn run(&mut self, mut plan: Plan) -> Result<()> {
        self.find_base(&plan);
        self.load_structure()?;
        if plan.base {
            self.check_dashboards()?;
        }
        if plan.dashboards {
            self.out.dashboards = true;
        }
        self.apply_tables(&plan)?;
        self.apply_fields(&plan)?;
        self.recompute_users_of_changed_fields();
        self.apply_primary_fields(&plan)?;
        self.index.sort_structure();
        self.apply_views(&plan)?;
        self.index.sort_structure();
        self.apply_records(&mut plan)?;
        self.apply_links(&plan)?;
        let lists = std::mem::take(&mut self.record_lists);
        self.index.sort_records(&lists, &self.created);
        self.derive()
    }

    /// The base: the one kept while it is still a Base and no other Base changed, else the
    /// lowest id of the Base objects.
    fn find_base(&mut self, plan: &Plan) {
        if !plan.full
            && let Some(kept) = &self.index.kept_base
        {
            let still = self.kdm_state.object_type(kept).is_ok_and(|ty| ty == BASE);
            if still && plan.bases.iter().all(|base| base == kept) {
                self.index.base = Some(kept.clone());
                return;
            }
        }
        self.index.base = ModelView::new(self.kdm_state).base();
        if self.index.base.is_some() {
            self.index.kept_base.clone_from(&self.index.base);
        }
    }

    fn load_structure(&mut self) -> Result<()> {
        if let Some(base) = &self.index.base {
            self.tables = live(self.kdm_state, base, "tables")?;
        }
        for table in &self.tables {
            let fields = live(self.kdm_state, table, "fields")?;
            for field in &fields {
                self.field_table.entry(field.clone()).or_insert_with(|| table.clone());
            }
            self.table_fields.insert(table.clone(), fields);
            let views = live(self.kdm_state, table, "views")?;
            for view in &views {
                self.view_table.entry(view.clone()).or_insert_with(|| table.clone());
            }
            self.table_views.insert(table.clone(), views);
        }
        Ok(())
    }

    /// Compares the base's dashboards with the list last applied.
    fn check_dashboards(&mut self) -> Result<()> {
        let encoded = Index::dashboards_of(self.kdm_state, self.index.base.as_ref())?;
        if self.index.dashboards.as_deref() != Some(encoded.as_str()) {
            if self.index.dashboards.is_some() || encoded != "[]" {
                self.out.dashboards = true;
            }
            self.index.dashboards = Some(encoded);
        }
        Ok(())
    }

    /// Gives the rows `ids` (in list order) increasing positions, moving as few as possible;
    /// `fresh` rows' positions do not count. Answers the rows whose position changed.
    fn place_rows(&mut self, ids: &[i64], fresh: &HashSet<i64>, position: fn(&mut Index, i64) -> Option<&mut i64>) -> Vec<i64> {
        let current: Vec<Option<i64>> = ids.iter().map(|id| if fresh.contains(id) { None } else { position(self.index, *id).copied() }).collect();
        let mut moved = Vec::new();
        for ((id, before), wanted) in ids.iter().zip(&current).zip(place(&current)) {
            if *before != Some(wanted) {
                if let Some(at) = position(self.index, *id) {
                    *at = wanted;
                }
                if before.is_some() {
                    moved.push(*id);
                }
            }
        }
        moved
    }

    // -----------------------------------------------------------------------
    // Tables.

    fn apply_tables(&mut self, plan: &Plan) -> Result<()> {
        let listed: HashSet<ObjectId> = self.tables.iter().cloned().collect();
        let mut doomed: BTreeSet<i64> = plan.gone_tables.iter().copied().collect();
        for table in &plan.tables {
            if !listed.contains(table)
                && let Some(id) = self.index.live_table(table)
            {
                doomed.insert(id);
            }
        }
        if plan.base {
            for row in self.index.tables.values() {
                if !listed.contains(&row.object) {
                    doomed.insert(row.id);
                }
            }
        }
        for id in doomed {
            self.delete_table(id);
        }

        let targets: Vec<ObjectId> =
            self.tables.iter().filter(|table| plan.full || plan.tables.contains(*table) || self.index.live_table(table).is_none()).cloned().collect();
        let view = self.view();
        let mut fresh: HashSet<i64> = HashSet::new();
        for table in &targets {
            let data = view.table(table)?;
            let meta_json = json_text(&data.meta);
            let times = times::of(self.kdm_state, table)?;
            match self.index.live_table(table) {
                Some(id) => {
                    let Some(row) = self.index.tables.get_mut(&id) else {
                        continue;
                    };
                    let same = row.name == data.name
                        && row.title == data.title
                        && row.description == data.description
                        && row.meta_json == meta_json
                        && row.times == times;
                    if !same {
                        row.name = data.name;
                        row.title = data.title;
                        row.description = data.description;
                        row.meta_json = meta_json;
                        row.times = times;
                        self.out.tables.insert(id);
                    }
                }
                None => {
                    let id = self.index.table_ids.assign(table);
                    self.index.tables.insert(
                        id,
                        TableRow {
                            id,
                            object: table.clone(),
                            name: data.name,
                            title: data.title,
                            description: data.description,
                            meta_json,
                            primary_field: None,
                            position: 0,
                            times,
                        },
                    );
                    self.out.tables.insert(id);
                    self.reconcile.insert(table.clone());
                    fresh.insert(id);
                }
            }
            if plan.full || plan.tables.contains(table) {
                self.reconcile.insert(table.clone());
            }
        }
        // Positions follow the base's list.
        if plan.base || !fresh.is_empty() {
            let ids: Vec<i64> = self.tables.iter().filter_map(|table| self.index.live_table(table)).collect();
            for id in self.place_rows(&ids, &fresh, |index, id| index.tables.get_mut(&id).map(|row| &mut row.position)) {
                self.out.tables.insert(id);
            }
        }
        Ok(())
    }

    /// Deletes a table with its fields, views and records, and drops links from or to its
    /// records.
    fn delete_table(&mut self, id: i64) {
        if self.index.tables.remove(&id).is_none() {
            return;
        }
        self.out.tables.insert(id);
        let fields: Vec<i64> = self.index.fields.values().filter(|field| field.field.table_id == id).map(FieldRow::id).collect();
        for field in fields {
            self.fields_changed.insert(field);
            self.drop_field(field);
        }
        let views: Vec<i64> = self.index.views.values().filter(|view| view.table == id).map(|view| view.id).collect();
        for view in views {
            self.index.views.remove(&view);
        }
        let records: Vec<i64> = self.index.records.iter().flatten().filter(|record| record.table == id).map(|record| record.id).collect();
        for record in records {
            if let Some(record) = self.index.take_record(record) {
                self.out.deleted.insert((id, record.key.to_string()));
            }
        }
        self.record_lists.insert(id);
        let mut linkers: BTreeSet<(i64, i64)> = BTreeSet::new();
        let mut doomed: Vec<i64> = Vec::new();
        for link in self.index.links.values() {
            if link.to_table == id && link.from_table != id {
                linkers.insert((link.from, link.field));
            }
            if link.from_table == id || link.to_table == id {
                doomed.push(link.id);
            }
        }
        for (record, link) in linkers {
            self.seed(record, Seed::Link(link));
        }
        for link in doomed {
            self.index.remove_link(link);
        }
        self.schemas.remove(&id);
    }

    /// Deletes a field's row, keeping its name for the view configurations naming it.
    fn drop_field(&mut self, id: i64) -> Option<FieldRow> {
        let row = self.index.fields.remove(&id)?;
        self.index.gone_field_names.insert(id, row.field.name.clone());
        Some(row)
    }

    // -----------------------------------------------------------------------
    // Fields.

    fn apply_fields(&mut self, plan: &Plan) -> Result<()> {
        if plan.fields.is_empty() && plan.gone_fields.is_empty() && self.reconcile.is_empty() {
            return Ok(());
        }
        let table_of =
            |apply: &Self, field: &ObjectId| -> Option<i64> { apply.field_table.get(field).and_then(|table| apply.index.live_table(table)) };
        // Deletions: gone fields, changed fields no table lists, and rows a reconciled table does
        // not list.
        let reconciled: HashSet<i64> = self.reconcile.iter().filter_map(|table| self.index.live_table(table)).collect();
        let mut doomed: Vec<(i64, i64)> = Vec::new();
        for id in &plan.gone_fields {
            if let Some(row) = self.index.fields.get(id) {
                doomed.push((*id, row.field.table_id));
            }
        }
        for row in self.index.fields.values() {
            let listed_in = table_of(self, &row.object);
            let unlisted = listed_in.is_none() && (plan.fields.contains(&row.object) || plan.full);
            let left = reconciled.contains(&row.field.table_id) && listed_in != Some(row.field.table_id);
            if unlisted || left {
                doomed.push((row.id(), row.field.table_id));
            }
        }
        for (id, table) in doomed {
            if self.drop_field(id).is_some() {
                self.field_changed(table, true);
                self.fields_changed.insert(id);
            }
        }

        // Targets: changed listed fields, and listed fields of reconciled tables without a row.
        let mut targets: Vec<(ObjectId, i64)> = Vec::new();
        for table in &self.tables {
            let Some(table_id) = self.index.live_table(table) else {
                continue;
            };
            let reconciled = self.reconcile.contains(table);
            for field in self.table_fields.get(table).into_iter().flatten() {
                if self.field_table.get(field) != Some(table) {
                    continue;
                }
                if plan.full || plan.fields.contains(field) || (reconciled && self.index.live_field(field).is_none()) {
                    targets.push((field.clone(), table_id));
                }
            }
        }
        let view = self.view();
        let mut data = Vec::with_capacity(targets.len());
        for (field, _) in &targets {
            data.push(view.field(field)?);
        }
        // New rows first, so options can name them.
        let mut fresh: HashSet<i64> = HashSet::new();
        let mut before: HashMap<i64, FieldBefore> = HashMap::new();
        let mut new_stored: Vec<(i64, String)> = Vec::new();
        for ((field, table_id), wanted) in targets.iter().zip(&data) {
            if let Some(id) = self.index.live_field(field) {
                if let Some(row) = self.index.fields.get(&id) {
                    before.insert(id, FieldBefore::of(row));
                }
                continue;
            }
            let revived = self.index.field_ids.id(field).is_some();
            let id = self.index.field_ids.assign(field);
            self.index.gone_field_names.remove(&id);
            fresh.insert(id);
            self.fields_changed.insert(id);
            // A brand-new stored field has no cells yet: only formulas naming it can change.
            if revived || is_derived_type(&wanted.field_type) {
                self.field_changed(*table_id, true);
            } else {
                self.field_changed(*table_id, false);
                new_stored.push((*table_id, wanted.name.clone()));
            }
            let row = FieldRow {
                object: field.clone(),
                field: Field {
                    id,
                    document_id: self.document_id.clone(),
                    table_id: *table_id,
                    name: wanted.name.clone(),
                    field_type: wanted.field_type.clone(),
                    ..Field::default()
                },
                options_json: String::new(),
                meta_json: String::new(),
            };
            before.insert(id, FieldBefore::of(&row));
            self.index.fields.insert(id, row);
        }
        for ((field, table_id), wanted) in targets.iter().zip(data) {
            let Some(id) = self.index.live_field(field) else {
                continue;
            };
            let Some(row) = before.remove(&id) else {
                continue;
            };
            let index = &*self.index;
            let options = options_from_kdm(&wanted.options, |object| {
                index
                    .live_table(object)
                    .or_else(|| index.live_field(object))
                    .or_else(|| index.table_ids.id(object))
                    .or_else(|| index.field_ids.id(object))
            });
            let options_json = json_text(&options);
            let meta_json = json_text(&wanted.meta);
            let times = times::of(self.kdm_state, field)?;
            let same = row.times == times
                && row.table_id == *table_id
                && row.name == wanted.name
                && row.title == wanted.title
                && row.field_type == wanted.field_type
                && row.required == wanted.required
                && row.readonly == wanted.readonly
                && row.options_json == options_json
                && row.formula == wanted.formula
                && row.ai_prompt == wanted.ai_prompt
                && row.meta_json == meta_json;
            if same {
                continue;
            }
            let derived = is_derived_type(&row.field_type) || is_derived_type(&wanted.field_type);
            // A select's choices are the names its cells show.
            let select = cells::CellKind::of(&wanted.field_type).is_select();
            let affects_values = !fresh.contains(&id)
                && (row.table_id != *table_id
                    || row.name != wanted.name
                    || is_computed(&row.field_type) != is_computed(&wanted.field_type)
                    || (select && row.options_json != options_json)
                    || (derived && (row.field_type != wanted.field_type || row.options_json != options_json || row.formula != wanted.formula)));
            let link_field = !fresh.contains(&id) && (wanted.field_type == "linkToRecord" || row.field_type == "linkToRecord");
            if let Some(target) = self.index.fields.get_mut(&id) {
                let f = &mut target.field;
                f.table_id = *table_id;
                f.name = wanted.name;
                f.title = wanted.title;
                f.field_type = wanted.field_type;
                f.required = wanted.required;
                f.readonly = wanted.readonly;
                f.options = json::object(&options_json);
                f.formula = wanted.formula;
                f.ai_prompt = wanted.ai_prompt;
                f.meta = json::object(&meta_json);
                f.created_at = times.created_at;
                f.updated_at = times.updated_at;
                target.options_json = options_json;
                target.meta_json = meta_json;
            }
            self.field_changed(*table_id, affects_values);
            if affects_values {
                self.fields_changed.insert(id);
            }
            if link_field {
                self.link_fields.insert(field.clone());
            }
        }
        // A new stored field changes values only through formulas naming it.
        for (table_id, name) in new_stored {
            if self.formulas_name(table_id, Some(&name)) {
                self.recompute_tables.insert(table_id);
            }
        }
        // Positions follow each reconciled table's list; a reorder changes values only through
        // formulas reading values derived after them.
        let reconcile: Vec<ObjectId> = self.reconcile.iter().cloned().collect();
        for table in reconcile {
            let Some(table_id) = self.index.live_table(&table) else {
                continue;
            };
            let ids: Vec<i64> = self.table_fields.get(&table).into_iter().flatten().filter_map(|field| self.index.live_field(field)).collect();
            let moved = self.place_rows(&ids, &fresh, |index, id| index.fields.get_mut(&id).map(|row| &mut row.field.order));
            if !moved.is_empty() {
                let formulas = self.formulas_name(table_id, None);
                self.field_changed(table_id, formulas);
            }
        }
        Ok(())
    }

    /// Whether a live formula of the table names `name` (`None`: whether it has formulas).
    fn formulas_name(&self, table_id: i64, name: Option<&str>) -> bool {
        self.index.fields.values().filter(|row| row.field.table_id == table_id && row.field.field_type == "formula").any(|row| match name {
            None => true,
            Some(name) => formula_references(&row.field.formula).iter().any(|named| named == name),
        })
    }

    /// Recomputes the tables whose lookups or rollups name a field in `fields_changed`.
    fn recompute_users_of_changed_fields(&mut self) {
        if self.fields_changed.is_empty() {
            return;
        }
        for row in self.index.fields.values() {
            if !matches!(row.field.field_type.as_str(), "lookup" | "rollup") {
                continue;
            }
            let names = |key: &str| self.fields_changed.contains(&json::int_option(&row.field.options, key));
            if names("linkField") || names("targetField") {
                self.recompute_tables.insert(row.field.table_id);
            }
        }
    }

    fn field_changed(&mut self, table_id: i64, affects_values: bool) {
        self.out.schema.insert(table_id);
        self.schemas.remove(&table_id);
        if affects_values {
            self.recompute_tables.insert(table_id);
        }
    }

    /// Applies the primary field of tables whose row or fields changed.
    fn apply_primary_fields(&mut self, plan: &Plan) -> Result<()> {
        let tables: Vec<ObjectId> = self
            .tables
            .iter()
            .filter(|table| {
                plan.full
                    || plan.tables.contains(*table)
                    || self.reconcile.contains(*table)
                    || self.index.live_table(table).is_some_and(|id| self.out.schema.contains(&id))
            })
            .cloned()
            .collect();
        let view = self.view();
        for table in tables {
            let Some(table_id) = self.index.live_table(&table) else {
                continue;
            };
            let primary = view.table(&table)?.primary_field;
            let updated_at = times::of(self.kdm_state, &table)?.updated_at;
            let primary_id = primary.and_then(|field| self.index.live_field(&field));
            if let Some(row) = self.index.tables.get_mut(&table_id)
                && row.primary_field != primary_id
            {
                row.primary_field = primary_id;
                row.times.updated_at = updated_at;
                self.out.tables.insert(table_id);
                self.primary_changed.insert(table_id);
            }
            let mut flagged = false;
            for row in self.index.fields.values_mut() {
                if row.field.table_id == table_id && row.field.is_primary != (primary_id == Some(row.field.id)) {
                    row.field.is_primary = primary_id == Some(row.field.id);
                    flagged = true;
                }
            }
            if flagged {
                self.out.schema.insert(table_id);
                self.schemas.remove(&table_id);
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Views.

    fn apply_views(&mut self, plan: &Plan) -> Result<()> {
        // A view config names fields by object id and is compared by name: views of a table
        // whose fields changed are applied again.
        if plan.views.is_empty() && plan.gone_views.is_empty() && self.reconcile.is_empty() && self.out.schema.is_empty() {
            return Ok(());
        }
        let reconciled: HashSet<i64> = self.reconcile.iter().filter_map(|table| self.index.live_table(table)).collect();
        let mut doomed: Vec<i64> = plan.gone_views.clone();
        for row in self.index.views.values() {
            let listed_in = self.view_table.get(&row.object).and_then(|table| self.index.live_table(table));
            let unlisted = listed_in.is_none() && (plan.views.contains(&row.object) || plan.full);
            let left = reconciled.contains(&row.table) && listed_in != Some(row.table);
            if unlisted || left {
                doomed.push(row.id);
            }
        }
        for id in doomed {
            if self.index.views.remove(&id).is_some() {
                self.out.views.insert(id);
            }
        }

        let mut targets: Vec<(ObjectId, ObjectId, i64)> = Vec::new();
        for table in &self.tables {
            let Some(table_id) = self.index.live_table(table) else {
                continue;
            };
            let reconciled = self.reconcile.contains(table);
            for view in self.table_views.get(table).into_iter().flatten() {
                if self.view_table.get(view) != Some(table) {
                    continue;
                }
                if plan.full
                    || plan.views.contains(view)
                    || (reconciled && self.index.live_view(view).is_none())
                    || self.out.schema.contains(&table_id)
                {
                    targets.push((view.clone(), table.clone(), table_id));
                }
            }
        }
        let mut fresh: HashSet<i64> = HashSet::new();
        for (view, table, table_id) in &targets {
            let data = read_view(self.kdm_state, view)?;
            let times = times::of(self.kdm_state, view)?;
            let id = match self.index.live_view(view) {
                Some(id) => {
                    if let Some(row) = self.index.views.get_mut(&id) {
                        let same = row.table == *table_id
                            && row.title == data.title
                            && row.view_type == data.view_type
                            && row.locked == data.locked
                            && row.times == times;
                        if !same {
                            row.table = *table_id;
                            row.title.clone_from(&data.title);
                            row.view_type.clone_from(&data.view_type);
                            row.locked = data.locked;
                            row.times = times;
                            self.out.views.insert(id);
                        }
                    }
                    id
                }
                None => {
                    let id = self.index.view_ids.assign(view);
                    self.index.views.insert(
                        id,
                        ViewRow {
                            id,
                            object: view.clone(),
                            table: *table_id,
                            title: data.title.clone(),
                            view_type: data.view_type.clone(),
                            locked: data.locked,
                            position: 0,
                            times,
                        },
                    );
                    self.out.views.insert(id);
                    fresh.insert(id);
                    id
                }
            };
            let fields = self.table_fields.get(table).cloned().unwrap_or_default();
            if self.index.apply_view_state(id, &data, &fields, false) {
                self.out.views.insert(id);
            }
        }
        let reconcile: Vec<ObjectId> = self.reconcile.iter().cloned().collect();
        for table in reconcile {
            let ids: Vec<i64> = self.table_views.get(&table).into_iter().flatten().filter_map(|view| self.index.live_view(view)).collect();
            for id in self.place_rows(&ids, &fresh, |index, id| index.views.get_mut(&id).map(|row| &mut row.position)) {
                self.out.views.insert(id);
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Records.

    fn apply_records(&mut self, plan: &mut Plan) -> Result<()> {
        for id in plan.gone_records.clone() {
            self.delete_record(id);
        }
        let reconcile: Vec<ObjectId> = self.reconcile.iter().cloned().collect();
        for table in reconcile {
            self.reconcile_records(&table, plan)?;
        }
        let records: Vec<ObjectId> = plan.records.iter().cloned().collect();
        for record in records {
            let Some((id, table_id)) = self.index.live_record(&record) else {
                continue;
            };
            // The record's time of change is the KDM state's: a write stamps it, a recompute does not.
            let updated_at = times::of(self.kdm_state, &record)?.updated_at;
            if let Some(row) = self.index.record_mut(id) {
                row.updated_at = updated_at;
            }
            if self.full || self.created.contains(&id) {
                if !self.full && self.history.is_some() {
                    let schema = self.schema(table_id);
                    let cells = objects::stored_values(self.kdm_state, &schema, &record)?;
                    self.log(table_id, id, None, HistoryAction::Create, Value::Null, Value::Object(cells));
                }
                self.seed(id, Seed::All);
                continue;
            }
            let schema = self.schema(table_id);
            let cells = objects::stored_values(self.kdm_state, &schema, &record)?;
            let before = json::object(&self.index.record(id).map(|row| row.values.clone()).unwrap_or_default());
            let mut changed = HashSet::new();
            for (name, field_id) in &schema.stored_by_name {
                let (old, new) = (before.get(name).unwrap_or(&Value::Null), cells.get(name).unwrap_or(&Value::Null));
                if !json::equal(old, new) {
                    changed.insert(name.clone());
                    if self.history.is_some() {
                        self.log(table_id, id, Some(*field_id), HistoryAction::Update, old.clone(), new.clone());
                    }
                }
            }
            if changed.is_empty() {
                continue;
            }
            if self.underived() {
                self.store_values(id, table_id, record.as_str(), &before, None, cells);
            } else {
                self.seed(id, Seed::Names(changed));
            }
        }
        Ok(())
    }

    /// Notes one record change for the history, when asked for.
    fn log(&mut self, table_id: i64, record_id: i64, field_id: Option<i64>, action: HistoryAction, before: Value, after: Value) {
        if let Some(history) = self.history.as_mut() {
            history.push(RecordEvent { table_id, record_id, field_id, action, before, after });
        }
    }

    /// Inserts, revives and deletes a table's record rows to match its list, and positions them.
    fn reconcile_records(&mut self, table: &ObjectId, plan: &mut Plan) -> Result<()> {
        let Some(table_id) = self.index.live_table(table) else {
            return Ok(());
        };
        let listed = self.kdm_state.list(table, "records")?;
        // A table changed otherwise (its name, its fields) lists the records it had: nothing to do.
        if !plan.full && self.index.lists_records(table_id, &listed) {
            return Ok(());
        }
        let mut seen = HashSet::new();
        let listed: Vec<ObjectId> = listed.into_iter().filter(|item| self.kdm_state.exists(item) && seen.insert(item.clone())).collect();
        let mut existing: HashMap<ObjectId, (i64, i64)> = HashMap::new();
        for id in self.index.table_records.get(&table_id).into_iter().flatten() {
            if let Some(row) = self.index.record(*id).filter(|row| row.table == table_id) {
                existing.insert(row.key.clone(), (row.id, row.position));
            }
        }
        let current: Vec<Option<i64>> = listed.iter().map(|record| existing.get(record).map(|(_, position)| *position)).collect();
        let placed = place(&current);
        let mut reordered = false;
        for ((record, before), position) in listed.iter().zip(&current).zip(placed) {
            match existing.remove(record) {
                Some((id, _)) => {
                    if *before != Some(position) {
                        if let Some(row) = self.index.record_mut(id) {
                            row.position = position;
                        }
                        reordered = true;
                        self.record_lists.insert(table_id);
                    }
                    if plan.full {
                        plan.records.insert(record.clone());
                    }
                }
                None => {
                    let schema = self.schema(table_id);
                    let values = Value::Object(objects::stored_values(self.kdm_state, &schema, record)?).to_string();
                    let times = times::of(self.kdm_state, record)?;
                    let created_by = self.kdm_state.get(record, "createdBy")?.as_str().unwrap_or_default().to_owned();
                    let id = self.index.record_ids.assign(record);
                    if let Some(moved) = self.index.record(id).map(|row| row.table) {
                        self.record_lists.insert(moved);
                    }
                    self.index.put_record(RecordRow {
                        id,
                        key: record.clone(),
                        table: table_id,
                        position,
                        created_at: times.created_at,
                        updated_at: times.updated_at,
                        created_by,
                        values,
                    });
                    self.record_lists.insert(table_id);
                    self.created.insert(id);
                    plan.records.insert(record.clone());
                    self.out.upserted.push((table_id, record.to_string()));
                }
            }
        }
        for (_, (id, _)) in existing {
            self.delete_record(id);
        }
        if reordered {
            self.out.reordered.insert(table_id);
        }
        Ok(())
    }

    /// Deletes a live record row, drops its links, and seeds the records that linked to it.
    fn delete_record(&mut self, id: i64) {
        let Some(row) = self.index.record(id).map(|row| (row.table, row.key.clone())) else {
            return;
        };
        let (table_id, key) = row;
        let linkers: BTreeSet<(i64, i64)> =
            self.index.links_to(id).filter(|link| link.to_table == table_id).map(|link| (link.from, link.field)).collect();
        for (record, link) in linkers {
            if record != id {
                self.seed(record, Seed::Link(link));
            }
        }
        if let Some(row) = self.index.take_record(id)
            && self.history.is_some()
        {
            self.log(table_id, id, None, HistoryAction::Delete, Value::Object(json::object(&row.values)), Value::Null);
        }
        let doomed: Vec<i64> = self.index.links.values().filter(|link| link.from == id || link.to == id).map(|link| link.id).collect();
        for link in doomed {
            self.index.remove_link(link);
        }
        self.record_lists.insert(table_id);
        self.out.deleted.insert((table_id, key.to_string()));
    }

    /// Whether no live table has a derived field.
    fn underived(&mut self) -> bool {
        if let Some(underived) = self.underived {
            return underived;
        }
        let tables: Vec<i64> = self.index.tables.keys().copied().collect();
        let underived = tables.into_iter().all(|table| !self.schema(table).fields.iter().any(derive::is_derived));
        self.underived = Some(underived);
        underived
    }

    /// A live table's live fields in order, as derivation reads them.
    fn schema(&mut self, table_id: i64) -> Rc<TableSchema> {
        if let Some(schema) = self.schemas.get(&table_id) {
            return Rc::clone(schema);
        }
        let mut rows: Vec<&FieldRow> = self.index.fields.values().filter(|row| row.field.table_id == table_id).collect();
        rows.sort_by_key(|row| (row.field.order, row.field.id));
        let schema = Rc::new(TableSchema::new(rows.into_iter().map(|row| (row.field.clone(), Some(row.object.to_string()))).collect()));
        self.schemas.insert(table_id, Rc::clone(&schema));
        schema
    }

    /// Writes a record's recomputed `values` over its values `before` (a record this apply
    /// created: `before` is empty and `created` holds its values' text). Answers the names whose
    /// values changed.
    fn store_values(
        &mut self,
        id: i64,
        table: i64,
        key: &str,
        before: &Map<String, Value>,
        created: Option<&str>,
        values: Map<String, Value>,
    ) -> HashSet<String> {
        let changed = derive::changed_names(before, &values);
        if changed.is_empty() {
            if created.is_some() {
                self.out.upserted.push((table, key.to_owned()));
            }
            return changed;
        }
        let encoded = Value::Object(values).to_string();
        if created != Some(encoded.as_str())
            && let Some(row) = self.index.record_mut(id)
        {
            row.values = encoded;
        }
        self.out.upserted.push((table, key.to_owned()));
        changed
    }

    // -----------------------------------------------------------------------
    // Links.

    fn apply_links(&mut self, plan: &Plan) -> Result<()> {
        let scan = plan.full || !self.link_fields.is_empty();
        if plan.links.is_empty() && plan.gone_links.is_empty() && !scan {
            return Ok(());
        }
        let mut groups: BTreeSet<(ObjectId, ObjectId)> = BTreeSet::new();
        let mut changed: HashMap<(ObjectId, ObjectId), Vec<LinkData>> = HashMap::new();
        for link in &plan.links {
            let data = read_link(self.kdm_state, link)?;
            groups.insert((data.from.clone(), data.field.clone()));
            changed.entry((data.from.clone(), data.field.clone())).or_default().push(data);
        }
        for id in &plan.gone_links {
            if let Some(group) = self.delete_link_row(*id) {
                groups.insert(group);
            }
        }
        // Everything, or a link field's new options: the links readers show, from one scan.
        let mut shown: HashMap<(ObjectId, ObjectId), Vec<LinkData>> = HashMap::new();
        if scan {
            for link in self.view().links()? {
                if plan.full || self.link_fields.contains(&link.field) {
                    groups.insert((link.from.clone(), link.field.clone()));
                    shown.entry((link.from.clone(), link.field.clone())).or_default().push(link);
                }
            }
        }
        if plan.full {
            let keep: HashSet<&ObjectId> = shown.values().flatten().map(|link| &link.id).collect();
            let doomed: Vec<i64> = self.index.links.values().filter(|link| !keep.contains(&link.object)).map(|link| link.id).collect();
            for id in doomed {
                if let Some(group) = self.delete_link_row(id) {
                    groups.insert(group);
                }
            }
        }
        for field in self.link_fields.clone() {
            let Some(field_id) = self.index.live_field(&field) else {
                continue;
            };
            let froms: Vec<i64> = self.index.links.values().filter(|link| link.field == field_id).map(|link| link.from).collect();
            for from in froms {
                if let Some(key) = self.index.record_ids.object(from) {
                    groups.insert((key.clone(), field.clone()));
                }
            }
        }
        for (from, field) in groups {
            let key = (from.clone(), field.clone());
            let wanted = match shown.remove(&key) {
                Some(links) => links,
                None if plan.full || self.link_fields.contains(&field) => Vec::new(),
                None => self.group_links(&from, &field, changed.get(&key))?,
            };
            self.reconcile_links(&from, &field, &wanted);
        }
        Ok(())
    }

    /// The links readers show for one `(from record, field)`, from the group's rows and its
    /// changed links: ends that are live records, once per target, one for a single-target
    /// field, lowest id first.
    fn group_links(&self, from: &ObjectId, field: &ObjectId, changed: Option<&Vec<LinkData>>) -> Result<Vec<LinkData>> {
        let mut candidates: Vec<LinkData> = changed.cloned().unwrap_or_default();
        if let (Some((from_id, _)), Some(field_id)) = (self.index.live_record(from), self.index.live_field(field)) {
            let objects: Vec<ObjectId> = self.index.links_from(from_id, field_id).map(|link| link.object.clone()).collect();
            for id in objects {
                if self.kdm_state.object_type(&id).is_ok_and(|ty| ty == LINK) {
                    candidates.push(read_link(self.kdm_state, &id)?);
                }
            }
        }
        candidates.sort_by(|a, b| a.id.cmp(&b.id));
        candidates.dedup_by(|a, b| a.id == b.id);
        let single = self.kdm_state.get(field, "options").ok().and_then(|options| options.get("allowMultiple").cloned()) == Some(Value::Bool(false));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for link in candidates {
            if link.from != *from || link.field != *field {
                continue;
            }
            if self.index.live_record(&link.to).is_none() || !seen.insert(link.to.clone()) {
                continue;
            }
            out.push(link);
            if single {
                break;
            }
        }
        Ok(out)
    }

    /// Drops a link row and seeds its source record. Answers its `(from record, field)`, so the
    /// group is reconciled too.
    fn delete_link_row(&mut self, id: i64) -> Option<(ObjectId, ObjectId)> {
        let row = self.index.remove_link(id)?;
        self.seed(row.from, Seed::Link(row.field));
        let from = self.index.record_ids.object(row.from)?.clone();
        let field = self.index.field_ids.object(row.field)?.clone();
        Some((from, field))
    }

    /// Makes one record's link rows of one field the links readers show, in their order: new
    /// links are appended when they come after the kept ones, else the rows are written anew.
    fn reconcile_links(&mut self, from: &ObjectId, field: &ObjectId, wanted: &[LinkData]) {
        let Some((from_id, from_table)) = self.index.live_record(from) else {
            return;
        };
        let Some(field_id) = self.index.live_field(field) else {
            return;
        };
        let targets: Vec<(ObjectId, i64, i64)> =
            wanted.iter().filter_map(|link| self.index.live_record(&link.to).map(|(to, table)| (link.id.clone(), to, table))).collect();
        let existing: Vec<(i64, ObjectId)> = self.index.links_from(from_id, field_id).map(|link| (link.id, link.object.clone())).collect();
        let same = existing.len() == targets.len() && existing.iter().zip(&targets).all(|((_, object), (wanted, _, _))| object == wanted);
        if same {
            return;
        }
        let wanted_ids: HashSet<&ObjectId> = targets.iter().map(|(object, _, _)| object).collect();
        let kept: Vec<&ObjectId> = existing.iter().map(|(_, object)| object).filter(|object| wanted_ids.contains(object)).collect();
        let appendable = kept.len() <= targets.len() && kept.iter().zip(&targets).all(|(kept, (wanted, _, _))| *kept == wanted);
        let (remove, insert_from): (Vec<i64>, usize) = if appendable {
            (existing.iter().filter(|(_, object)| !wanted_ids.contains(object)).map(|(id, _)| *id).collect(), kept.len())
        } else {
            (existing.iter().map(|(id, _)| *id).collect(), 0)
        };
        for id in remove {
            self.index.remove_link(id);
        }
        for (object, to, to_table) in targets.into_iter().skip(insert_from) {
            let id = self.index.take_link_id();
            self.index.insert_link(LinkRow { id, object, from_table, from: from_id, field: field_id, to_table, to });
        }
        self.seed(from_id, Seed::Link(field_id));
    }

    // -----------------------------------------------------------------------
    // Derived values.

    /// Recomputes the derived values of every seeded record and of the records that read them,
    /// and the field dependency graph when fields or tables changed.
    fn derive(&mut self) -> Result<()> {
        let mut seeds = std::mem::take(&mut self.seeds);
        for table in self.recompute_tables.clone() {
            for id in self.index.table_records.get(&table).cloned().unwrap_or_default() {
                seeds.entry(id).or_default().push(Seed::All);
            }
        }
        for table in self.primary_changed.clone() {
            let linkers: BTreeSet<(i64, i64)> =
                self.index.links.values().filter(|link| link.to_table == table).map(|link| (link.from, link.field)).collect();
            for (record, link) in linkers {
                seeds.entry(record).or_default().push(Seed::Link(link));
            }
        }
        let structure = !self.out.tables.is_empty() || !self.out.schema.is_empty();
        if seeds.is_empty() && self.index.cycle_labels.is_empty() && !structure {
            return Ok(());
        }
        let graph = derive::graph(self)?;
        if seeds.is_empty() && self.index.cycle_labels.is_empty() {
            self.index.deps = graph;
            return Ok(());
        }
        // A record whose cycle membership changed reads other inputs now.
        let cycles = if graph.has_cycles() { derive::cycles(self, &graph)? } else { HashMap::new() };
        let labels = derive::cycle_labels(&cycles);
        if self.index.cycle_labels != labels {
            let before = std::mem::take(&mut self.index.cycle_labels);
            let records: BTreeSet<&String> = before.keys().chain(labels.keys()).collect();
            for record in records {
                if before.get(record) != labels.get(record)
                    && let Ok(id) = record.parse::<i64>()
                {
                    seeds.entry(id).or_default().push(Seed::All);
                }
            }
            self.index.cycle_labels = labels;
        }
        if !seeds.is_empty() {
            derive::propagate(self, &graph, &cycles, seeds)?;
        }
        self.index.deps = graph;
        Ok(())
    }
}

impl DeriveSource for Apply<'_> {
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

impl DeriveHost for Apply<'_> {
    fn live_tables(&self) -> Result<Vec<(i64, Option<i64>)>> {
        Ok(self.index.tables.values().map(|row| (row.id, row.primary_field)).collect())
    }

    fn derive_schema(&mut self, table: i64) -> Result<Rc<TableSchema>> {
        Ok(self.schema(table))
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
        self.recomputed += 1;
        Ok(self.index.record(id).map(|row| row.values.clone()))
    }

    fn record_stored_values(&self, schema: &TableSchema, key: &str) -> Result<Map<String, Value>> {
        objects::stored_values(self.kdm_state, schema, &ObjectId::from_string(key.to_owned()))
    }

    fn store_derived(&mut self, id: i64, table: i64, key: &str, current: String, values: Map<String, Value>) -> Result<HashSet<String>> {
        // A record this apply created holds its stored cells already; what it reads as changed is
        // everything, as for a record that held nothing.
        let created = self.created.contains(&id);
        let before = if created { Map::new() } else { json::object(&current) };
        Ok(self.store_values(id, table, key, &before, created.then_some(current.as_str()), values))
    }
}
