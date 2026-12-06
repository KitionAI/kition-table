//! The document's in-memory index: what the relational projection held, derived from the KDM
//! replica when the document opens and never stored.
//!
//! [`Index::build`] reads a replica into rows keyed by integer ids ([`IdMap`], one per kind of
//! object): tables, fields and views with their order, records with their values (stored cells
//! by field name, then derived values, as compact JSON text like `values_json`) and each table's
//! order, the links readers show (`links_from`, `links_to`), and the field dependency graph. It
//! answers what a rebuild of the relational projection into an empty file writes, ids included
//! (`tests/index_build.rs` compares [`dump`] with [`sql_dump`]).
//!
//! Nothing reads it in production yet: the relational projection is still the live one.

mod build;
mod derive;
mod dump;
mod ids;
pub(crate) mod order;
mod rows;

use std::collections::{BTreeMap, HashMap};

use kition_kdm::ObjectId;

pub use self::dump::{dump, sql_dump};
pub use self::ids::IdMap;
pub use self::rows::{FieldRow, LinkRow, RecordRow, TableRow, ViewRow};
use crate::kdm::project::derive::Graph;

/// See the module documentation.
#[derive(Debug, Default)]
pub struct Index {
    base: Option<ObjectId>,
    table_ids: IdMap,
    field_ids: IdMap,
    view_ids: IdMap,
    record_ids: IdMap,
    link_ids: IdMap,
    tables: BTreeMap<i64, TableRow>,
    /// Live tables in the base's order.
    table_order: Vec<i64>,
    fields: BTreeMap<i64, FieldRow>,
    /// Each live table's live fields in order.
    table_fields: HashMap<i64, Vec<i64>>,
    views: BTreeMap<i64, ViewRow>,
    table_views: HashMap<i64, Vec<i64>>,
    /// Live records by id: the record of id `n` at `n - 1`.
    records: Vec<Option<RecordRow>>,
    /// Each live table's records in order.
    table_records: HashMap<i64, Vec<i64>>,
    links: BTreeMap<i64, LinkRow>,
    /// Link ids by `(from record, field)`, in link order.
    links_from: HashMap<(i64, i64), Vec<i64>>,
    /// Link ids by target record, in link order.
    links_to: HashMap<i64, Vec<i64>>,
    deps: Graph,
}

impl Index {
    /// The document's base, when it has one.
    pub fn base(&self) -> Option<&ObjectId> {
        self.base.as_ref()
    }

    pub fn table_ids(&self) -> &IdMap {
        &self.table_ids
    }

    pub fn field_ids(&self) -> &IdMap {
        &self.field_ids
    }

    pub fn view_ids(&self) -> &IdMap {
        &self.view_ids
    }

    pub fn record_ids(&self) -> &IdMap {
        &self.record_ids
    }

    pub fn link_ids(&self) -> &IdMap {
        &self.link_ids
    }

    /// The live tables in order.
    pub fn tables(&self) -> impl Iterator<Item = &TableRow> {
        self.table_order.iter().filter_map(|id| self.tables.get(id))
    }

    pub fn table(&self, id: i64) -> Option<&TableRow> {
        self.tables.get(&id)
    }

    /// A live table's fields in order.
    pub fn fields(&self, table: i64) -> impl Iterator<Item = &FieldRow> {
        self.table_fields.get(&table).into_iter().flatten().filter_map(|id| self.fields.get(id))
    }

    pub fn field(&self, id: i64) -> Option<&FieldRow> {
        self.fields.get(&id)
    }

    /// A live table's views in order.
    pub fn views(&self, table: i64) -> impl Iterator<Item = &ViewRow> {
        self.table_views.get(&table).into_iter().flatten().filter_map(|id| self.views.get(id))
    }

    pub fn view(&self, id: i64) -> Option<&ViewRow> {
        self.views.get(&id)
    }

    /// A live table's records in order.
    pub fn records(&self, table: i64) -> impl Iterator<Item = &RecordRow> {
        self.table_records.get(&table).into_iter().flatten().filter_map(|id| self.record(*id))
    }

    /// A live record.
    pub fn record(&self, id: i64) -> Option<&RecordRow> {
        usize::try_from(id).ok().and_then(|id| id.checked_sub(1)).and_then(|at| self.records.get(at)).and_then(Option::as_ref)
    }

    /// How many records are live.
    pub fn record_count(&self) -> usize {
        self.records.iter().filter(|record| record.is_some()).count()
    }

    pub fn link(&self, id: i64) -> Option<&LinkRow> {
        self.links.get(&id)
    }

    /// Every link readers show, by id.
    pub fn links(&self) -> impl Iterator<Item = &LinkRow> {
        self.links.values()
    }

    /// The links from `record` through `field`, in link order.
    pub fn links_from(&self, record: i64, field: i64) -> impl Iterator<Item = &LinkRow> {
        self.links_from.get(&(record, field)).into_iter().flatten().filter_map(|id| self.links.get(id))
    }

    /// The links to `record`, in link order.
    pub fn links_to(&self, record: i64) -> impl Iterator<Item = &LinkRow> {
        self.links_to.get(&record).into_iter().flatten().filter_map(|id| self.links.get(id))
    }

    fn record_mut(&mut self, id: i64) -> Option<&mut RecordRow> {
        usize::try_from(id).ok().and_then(|id| id.checked_sub(1)).and_then(|at| self.records.get_mut(at)).and_then(Option::as_mut)
    }
}
