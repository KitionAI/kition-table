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
//! [`Index::apply`] keeps it current after a write, from what the write changed, as the
//! relational projection's `project_changes` keeps its rows: only what the change names is
//! touched. A [`crate::TableFile`] holds one beside its relational projection and applies every
//! write to both; [`Index::apply_with_history`] also answers the record history the projection
//! writes, which the session keeps ([`crate::session::Session`]).
//!
//! Since stage 7 every read of a [`crate::TableFile`] is answered here ([`read`]): tables, fields,
//! views with their configuration and column layout, records, links. The relational projection is
//! still written beside it, and only tests compare it with the index. A table's cells are parsed
//! from a record's JSON text when they are first read and kept, with their sort keys
//! ([`Index::record_cells`]), until a write changes the record.

mod apply;
mod build;
mod cells;
mod derive;
mod dump;
mod ids;
pub(crate) mod order;
mod read;
mod rows;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use kition_kdm::ObjectId;

pub use self::cells::Cell;
pub use self::dump::{connection_sql_dump, dump, file_sql_dump, file_sql_history, sql_dump};
pub use self::ids::IdMap;
pub use self::rows::{FieldRow, LinkRow, RecordRow, TableRow, ViewRow};
use crate::kdm::project::derive::Graph;

/// See the module documentation.
#[derive(Debug, Default, Clone)]
pub struct Index {
    /// The document id rows name (`document_id` of tables, fields, views and records): the
    /// replica's, unless the session set its own ([`Index::set_document_id`]).
    document_id: String,
    base: Option<ObjectId>,
    /// The base an apply keeps while it is still a Base and no other Base changed; once found,
    /// it is not forgotten when the document has no base for a while.
    kept_base: Option<ObjectId>,
    table_ids: IdMap,
    field_ids: IdMap,
    view_ids: IdMap,
    record_ids: IdMap,
    /// Live link rows by link object.
    link_rows: HashMap<ObjectId, i64>,
    /// The id the next link row gets: a link row is never revived, a link shown again gets a new
    /// one.
    next_link: i64,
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
    /// The base's dashboards (their object ids, as JSON) when last applied, to notice a reorder.
    dashboards: Option<String>,
    /// The last names of deleted fields, which view configurations naming them keep.
    gone_field_names: HashMap<i64, String>,
    /// Each view's configuration and column layout as applied, deleted views' too.
    view_state: HashMap<i64, ViewState>,
    /// The `(record, field)` cycles last derived, by record id: field name to cycle label.
    cycle_labels: BTreeMap<String, BTreeMap<String, String>>,
    /// The table each deleted record was last in, by record id.
    gone_record_tables: HashMap<i64, i64>,
    /// Cells read so far, with their sort keys; a record's go when a write changes it.
    cells: RefCell<cells::CellCache>,
}

/// What a view's change is noticed by: its configuration with fields by name and id
/// (`view_refs::config_from_kdm`), and its column layout by field id: visible, width, position,
/// frozen.
#[derive(Debug, Default, Clone, PartialEq)]
struct ViewState {
    config: String,
    layout: BTreeMap<i64, (bool, i64, i64, bool)>,
}

impl Index {
    /// The document id the rows name.
    pub fn document_id(&self) -> &str {
        &self.document_id
    }

    /// Names the rows' document `document_id` (a session's own id, which may not be its KDM id).
    pub(crate) fn set_document_id(&mut self, document_id: String) {
        self.document_id = document_id;
    }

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

    /// The id of a link's row, while readers show the link.
    pub fn link_id(&self, link: &ObjectId) -> Option<i64> {
        self.link_rows.get(link).copied()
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

    /// Every live record, by id.
    pub fn live_records(&self) -> impl Iterator<Item = &RecordRow> {
        self.records.iter().flatten()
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

    /// The name a deleted field had when it was deleted.
    pub fn gone_field_name(&self, id: i64) -> Option<&str> {
        self.gone_field_names.get(&id).map(String::as_str)
    }

    /// The table a deleted record was in when it was deleted.
    pub fn gone_record_table(&self, id: i64) -> Option<i64> {
        self.gone_record_tables.get(&id).copied()
    }

    /// A live record, to change: the cells read of it are forgotten.
    fn record_mut(&mut self, id: i64) -> Option<&mut RecordRow> {
        self.cells.get_mut().forget(id);
        usize::try_from(id).ok().and_then(|id| id.checked_sub(1)).and_then(|at| self.records.get_mut(at)).and_then(Option::as_mut)
    }
}
