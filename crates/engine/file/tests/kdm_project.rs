//! What a table's KDM state gives its index (applied write by write, and whole), against the
//! legacy write path.
//!
//! The equivalence test applies one seeded random operation sequence twice: through the legacy
//! `TableFile` methods on one file, and through the model on a KDM state projected into a second
//! file. (`TableFile` itself now writes through the KDM, so the "legacy" side exercises its
//! commit path: id translation, the checks it keeps, and its own projection.) Both files must then read the same through the public read methods, ignoring timestamps,
//! actors, and integer ids (mapped by names and row keys). Where the legacy path is known to be
//! wrong and the KDM design fixes it, the sequence avoids the case or normalizes it, and a
//! targeted test asserts the new behavior:
//!
//! - Legacy derived values go stale: a lookup, rollup, or link chip refreshes only when its own
//!   record is saved, and a formula or schema change refreshes nothing. After each operation the
//!   test re-saves every legacy record until nothing changes, which is what the next edits of the
//!   records do; the projector refreshes dependents itself
//!   (`a_lookup_refreshes_when_its_target_record_changes`).
//! - Legacy `values_json` keeps a deleted field's value until the record is saved again (the
//!   re-save above drops it); the projection drops it at once
//!   (`deleting_a_field_drops_its_values_at_once`).
//! - Positions: both leave gaps, but legacy appends after `MAX(position)` over deleted rows too and
//!   a move writes a raw position, while the projection rewrites only the rows a move or insert
//!   must (`positions_keep_gaps_and_rewrite_few_rows`). Only the order is compared, and moves go
//!   to the end, which both express.
//! - Replacing links rewrites the legacy rows in the given order; the model keeps existing links
//!   and appends new ones, so replacements here keep kept targets in their order (a product
//!   follow-up: reordering links needs its own operation).
//! - Column layouts (`kition_view_fields`) of deleted fields: legacy keeps the rows, the
//!   projection writes rows only for live fields; only live fields' layouts are compared (a
//!   product follow-up: whether a restored field gets its old width back).
//! - Field type changes between stored and computed types: the model keeps the stored cells under
//!   a computed type (they show again after changing back), legacy overwrites them. Only
//!   stored-to-stored changes are generated.
//! - Deleting a link field: legacy keeps its link rows, and lookups through it still read them;
//!   the model deletes the links. Link fields a lookup or rollup uses are not deleted.
//! - A link field whose target table is gone makes legacy derivation fail for its whole record;
//!   tables other tables link to are not deleted.
//! - Changing `allowMultiple` to false: the model shows one link per record (the single-target
//!   merge rule), legacy keeps showing all. Not generated.
//! - Options naming a deleted table or field: legacy keeps the integer id; the projection keeps it
//!   while that row exists, and a rebuild into an empty file has no such row (null). Options
//!   naming a row that is not live compare as null.
//! - A formula reading a value derived after it: legacy evaluates formulas over the record's
//!   previous derived values, so it settles after re-saves; the projection evaluates such a
//!   formula again once the later value is known (`a_formula_reads_values_derived_after_it`).
//! - Circular references: the model refuses them ([`model::check_acyclic`]), legacy accepts
//!   them; operations the model refuses are skipped. A rollup whose target field is deleted
//!   aggregates whole records, which can close a cycle the model cannot refuse; legacy has no
//!   cycle handling and nests such values one level deeper on every save, without bound, so the
//!   sequence does not delete rollup targets. Cycles and long chains are covered against
//!   rebuilds and the arithmetic instead (`random_cycles_and_chains_stay_bounded_and_match_rebuilds`,
//!   `a_running_total_of_two_hundred_records_is_exact`, and the cycle tests).
//! - Filter trees, sorts, and groups have their own legacy tables, which the model does not have.
//!
//! At the end of each sequence, an index built from the KDM state and the KDM state applied again in
//! place must match the index applied write by write (ids kept in place).
//!
//! Here "projected" is a [`Projected`] document: the KDM state applied to an index with the record
//! history its session keeps (plan 2026-12-06-table-no-sqlite). Before stage 8 it was also
//! projected into relational tables and the two compared; since then every projection and rebuild
//! checks that the whole KDM state applied again to a copy of the index changes nothing
//! (`tests/common`), and that every id given out still names its object (plan D7).

#![allow(clippy::disallowed_methods, reason = "native timing tests read the clock")]

mod common;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::{Debug, Display};
use std::path::Path;
use std::time::Instant;

use kition_kdm::testing::Rng;
use kition_kdm::{ActorId, Changes, DocId, KdmState, ObjectId, Origin, Tx};
use kition_table_file::index::{self, Index};
use kition_table_file::kdm::cells::Texts;
use kition_table_file::kdm::model::{self, BaseSpec, TableIds};
use kition_table_file::kdm::read::ModelView;
use kition_table_file::kdm::{repair, schema};
use kition_table_file::{
    CreateOptions, Field, FieldPatch, FieldSpec, HistoryEntry, LinkRef, Record, Session, Table, TableChange, TableFile, TablePatch, TableSpec,
    ViewField, ViewFieldPatch, ViewPatch, ViewSpec,
};
use serde_json::{Map, Value, json};

fn ok<T, E: Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn some<T>(value: Option<T>, what: &str) -> T {
    value.unwrap_or_else(|| panic!("missing {what}"))
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap_or_else(|err| panic!("tempdir: {err}"))
}

fn person() -> Origin {
    Origin::person("user:test")
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// A new document (held in memory: the folder and the name are what a file on disk once took).
fn new_file(_dir: &Path, _name: &str) -> TableFile {
    ok(TableFile::create_in_memory(&CreateOptions { title: "Test".into(), ..Default::default() }))
}

fn new_kdm_state(actor: u64) -> KdmState {
    ok(KdmState::create(schema(), DocId::new(), ok(ActorId::from_u64(actor))))
}

fn write<R>(kdm_state: &mut KdmState, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<R>) -> R {
    ok(model::transact(kdm_state, &person(), f))
}

fn base_in(kdm_state: &mut KdmState) -> ObjectId {
    write(kdm_state, |tx| model::create_base(tx, &BaseSpec { title: "Test".into(), ..BaseSpec::default() }))
}

/// A KDM state applied to an index, with the record history its session keeps. The reads the tests
/// compare are the index's; every projection also checks that the whole KDM state applied again to
/// a copy of the index changes nothing, and that the ids given out before still name their
/// objects (`tests/common`).
struct Projected {
    index: RefCell<Index>,
    session: RefCell<Session>,
    /// Whether the index was ever applied (a first rebuild builds it).
    applied: RefCell<bool>,
    /// The base's title.
    title: RefCell<String>,
    document_id: String,
    /// How many record recomputations the last projection ran ([`index::last_recompute_count`]
    /// right after it, before the checks apply the KDM state again).
    recomputed: std::cell::Cell<u64>,
}

impl Projected {
    /// After a projection of `kdm_state` (`before`: the index before it): the title, and the
    /// checks of the module documentation.
    fn follow(&self, kdm_state: &KdmState, before: &Index, context: &str) {
        *self.applied.borrow_mut() = true;
        let index = self.index.borrow();
        *self.title.borrow_mut() = match index.base() {
            Some(base) => ok(kdm_state.get(base, "title")).as_str().unwrap_or_default().to_owned(),
            None => String::new(),
        };
        common::agrees_with_kdm_state(&index, kdm_state, context);
        common::ids_kept(before, &index, context);
    }
}

/// A new projected document: an empty index and a session of a new document id.
fn new_projected(dir: &Path, name: &str) -> Projected {
    let document_id = ok(new_file(dir, name).document_id());
    let mut index = Index::default();
    index.set_document_id(document_id.clone());
    Projected {
        index: RefCell::new(index),
        session: RefCell::new(Session::new(document_id.clone())),
        applied: RefCell::new(false),
        title: RefCell::new(String::new()),
        document_id,
        recomputed: std::cell::Cell::new(0),
    }
}

/// Applies what changed in `kdm_state` since the last call to `file`'s index.
fn project_into(file: &Projected, kdm_state: &mut KdmState, actor: &str, now: i64) -> TableChange {
    let changed = kdm_state.take_changes();
    project_changes_into(file, kdm_state, &changed, actor, now)
}

/// Applies `changed` to `file`'s index, its record history to the session.
fn project_changes_into(file: &Projected, kdm_state: &KdmState, changed: &Changes, actor: &str, now: i64) -> TableChange {
    let before = file.index.borrow().clone();
    let (indexed, events) = ok(file.index.borrow_mut().apply_with_history(kdm_state, changed));
    file.recomputed.set(index::last_recompute_count());
    file.session.borrow_mut().log(events, actor, now);
    file.follow(kdm_state, &before, "projection");
    indexed
}

/// Applies the whole of `kdm_state` to `file`'s index again, or builds it when it never was.
fn rebuild_into(file: &Projected, kdm_state: &KdmState, now: i64) {
    let before = file.index.borrow().clone();
    rebuild_both(file, kdm_state, now);
    file.follow(kdm_state, &before, "rebuild");
}

fn rebuild_both(file: &Projected, kdm_state: &KdmState, _now: i64) {
    if *file.applied.borrow() {
        ok(file.index.borrow_mut().apply_all(kdm_state));
    } else {
        let mut index = ok(Index::build(kdm_state));
        index.set_document_id(file.document_id.clone());
        *file.index.borrow_mut() = index;
    }
}

/// What the tests read of a document: a [`TableFile`]'s reads, or a [`Projected`] document's
/// (its index's and its session's).
trait Reads {
    fn list_tables(&self) -> kition_table_file::Result<Vec<Table>>;
    fn list_fields(&self, table_id: i64) -> kition_table_file::Result<Vec<Field>>;
    fn list_records(&self, table_id: i64) -> kition_table_file::Result<Vec<Record>>;
    fn count_records(&self, table_id: i64) -> kition_table_file::Result<i64>;
    fn list_record_links(&self, table_id: i64, record_id: i64, field_id: i64) -> kition_table_file::Result<Vec<LinkRef>>;
    fn list_record_history(&self, table_id: i64, record_id: i64, limit: i64, offset: i64) -> kition_table_file::Result<(Vec<HistoryEntry>, i64)>;
    fn list_view_fields(&self, view_id: i64) -> kition_table_file::Result<Vec<ViewField>>;
    fn title(&self) -> String;
    fn with_index<R>(&self, read: impl FnOnce(&Index) -> R) -> R;
}

impl Reads for TableFile {
    fn list_tables(&self) -> kition_table_file::Result<Vec<Table>> {
        TableFile::list_tables(self)
    }

    fn list_fields(&self, table_id: i64) -> kition_table_file::Result<Vec<Field>> {
        TableFile::list_fields(self, table_id)
    }

    fn list_records(&self, table_id: i64) -> kition_table_file::Result<Vec<Record>> {
        TableFile::list_records(self, table_id)
    }

    fn count_records(&self, table_id: i64) -> kition_table_file::Result<i64> {
        TableFile::count_records(self, table_id)
    }

    fn list_record_links(&self, table_id: i64, record_id: i64, field_id: i64) -> kition_table_file::Result<Vec<LinkRef>> {
        TableFile::list_record_links(self, table_id, record_id, field_id)
    }

    fn list_record_history(&self, table_id: i64, record_id: i64, limit: i64, offset: i64) -> kition_table_file::Result<(Vec<HistoryEntry>, i64)> {
        TableFile::list_record_history(self, table_id, record_id, limit, offset)
    }

    fn list_view_fields(&self, view_id: i64) -> kition_table_file::Result<Vec<ViewField>> {
        TableFile::list_view_fields(self, view_id)
    }

    fn title(&self) -> String {
        ok(self.info()).title
    }

    fn with_index<R>(&self, read: impl FnOnce(&Index) -> R) -> R {
        read(self.index())
    }
}

impl Reads for Projected {
    fn list_tables(&self) -> kition_table_file::Result<Vec<Table>> {
        Ok(self.index.borrow().read_tables())
    }

    fn list_fields(&self, table_id: i64) -> kition_table_file::Result<Vec<Field>> {
        Ok(self.index.borrow().read_fields(table_id))
    }

    fn list_records(&self, table_id: i64) -> kition_table_file::Result<Vec<Record>> {
        Ok(self.index.borrow().read_records_page(table_id, 0, 0))
    }

    fn count_records(&self, table_id: i64) -> kition_table_file::Result<i64> {
        Ok(self.index.borrow().count_records(table_id))
    }

    fn list_record_links(&self, table_id: i64, record_id: i64, field_id: i64) -> kition_table_file::Result<Vec<LinkRef>> {
        self.index.borrow().read_record_links(table_id, record_id, field_id)
    }

    fn list_record_history(&self, table_id: i64, record_id: i64, limit: i64, offset: i64) -> kition_table_file::Result<(Vec<HistoryEntry>, i64)> {
        self.session.borrow().record_history(table_id, record_id, limit, offset)
    }

    fn list_view_fields(&self, view_id: i64) -> kition_table_file::Result<Vec<ViewField>> {
        self.index.borrow().read_view_fields(view_id)
    }

    fn title(&self) -> String {
        self.title.borrow().clone()
    }

    fn with_index<R>(&self, read: impl FnOnce(&Index) -> R) -> R {
        read(&self.index.borrow())
    }
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

fn primary(title: &str) -> FieldSpec {
    FieldSpec { primary: true, required: true, ..field(title, "text") }
}

fn table_spec(title: &str, fields: Vec<FieldSpec>) -> TableSpec {
    TableSpec { title: title.into(), fields, ..TableSpec::default() }
}

fn nth<T: Clone + Debug>(items: &[T], index: usize) -> T {
    items.get(index).cloned().unwrap_or_else(|| panic!("no item {index} in {items:?}"))
}

// ---------------------------------------------------------------------------
// Snapshots: what the read methods show, with ids replaced by names and row keys by labels.

#[derive(Debug, PartialEq)]
struct Snapshot {
    title: String,
    tables: Vec<TableSnap>,
    /// History of records that are deleted, by record label.
    deleted: BTreeMap<String, Vec<HistorySnap>>,
}

#[derive(Debug, PartialEq)]
struct TableSnap {
    name: String,
    title: String,
    description: String,
    meta: Value,
    primary: Option<String>,
    fields: Vec<FieldSnap>,
    views: Vec<ViewSnap>,
    records: Vec<RecordSnap>,
}

#[derive(Debug, PartialEq)]
struct FieldSnap {
    name: String,
    title: String,
    field_type: String,
    required: bool,
    unique: bool,
    readonly: bool,
    is_primary: bool,
    options: Value,
    formula: String,
    ai_prompt: String,
    meta: Value,
}

#[derive(Debug, PartialEq)]
struct ViewSnap {
    title: String,
    view_type: String,
    locked: bool,
    config: Value,
    /// `(field, visible, width, position, frozen)` of live fields, by field name.
    fields: Vec<(String, bool, i64, i64, bool)>,
}

#[derive(Debug, PartialEq)]
struct RecordSnap {
    key: String,
    values: Value,
    links: Vec<(String, Vec<(String, String)>)>,
    history: Vec<HistorySnap>,
}

#[derive(Debug, PartialEq)]
struct HistorySnap {
    field: Option<String>,
    action: String,
    before: Value,
    after: Value,
}

/// Names of live tables and fields by integer id (fields as `table.field`), and the plain name of
/// every field row, live or not.
struct Names {
    tables: HashMap<i64, String>,
    fields: HashMap<i64, String>,
    any_field: HashMap<i64, String>,
}

fn names(file: &impl Reads) -> Names {
    file.with_index(|index| {
        let mut tables = HashMap::new();
        let mut fields = HashMap::new();
        for table in index.tables() {
            tables.insert(table.id, table.name.clone());
            for field in index.fields(table.id) {
                fields.insert(field.id(), format!("{}.{}", table.name, field.field.name));
            }
        }
        // Every field that had a row: live ones by their name, deleted ones by their last.
        let mut any_field = HashMap::new();
        for id in 1..=i64::try_from(index.field_ids().len()).unwrap_or(i64::MAX) {
            let name = match index.field(id) {
                Some(row) => Some(row.field.name.clone()),
                None => index.gone_field_name(id).map(str::to_owned),
            };
            if let Some(name) = name {
                any_field.insert(id, name);
            }
        }
        Names { tables, fields, any_field }
    })
}

/// Row keys to labels; a key without a label stands for itself.
struct Labels(HashMap<String, String>);

impl Labels {
    fn identity() -> Self {
        Self(HashMap::new())
    }

    fn of(&self, key: &str) -> String {
        self.0.get(key).cloned().unwrap_or_else(|| key.to_owned())
    }

    /// Numbers as floats, row keys as labels, recursively.
    fn value(&self, value: &Value) -> Value {
        match value {
            Value::Number(number) => Value::from(number.as_f64().unwrap_or_default()),
            Value::String(text) => Value::String(self.of(text)),
            Value::Array(items) => Value::Array(items.iter().map(|item| self.value(item)).collect()),
            Value::Object(map) => Value::Object(map.iter().map(|(key, item)| (key.clone(), self.value(item))).collect()),
            other => other.clone(),
        }
    }

    /// A record's values: top-level nulls dropped (legacy stores cleared cells as null).
    fn values(&self, values: &Value) -> Value {
        match values {
            Value::Object(map) => {
                Value::Object(map.iter().filter(|(_, value)| !value.is_null()).map(|(key, value)| (key.clone(), self.value(value))).collect())
            }
            other => self.value(other),
        }
    }
}

fn options_snap(options: &Map<String, Value>, names: &Names, labels: &Labels) -> Value {
    let mut out = Map::new();
    for (key, value) in options {
        let id = value.as_i64();
        let named = |map: &HashMap<i64, String>| id.and_then(|id| map.get(&id)).map_or(Value::Null, |name| Value::String(name.clone()));
        let mapped = match key.as_str() {
            "targetTable" | "sourceTable" => named(&names.tables),
            "linkField" | "targetField" | "symmetricField" => named(&names.fields),
            _ => labels.value(value),
        };
        out.insert(key.clone(), mapped);
    }
    Value::Object(out)
}

fn history_snap(file: &impl Reads, table_id: i64, record_id: i64, names: &Names, labels: &Labels) -> Vec<HistorySnap> {
    let (entries, _) = ok(file.list_record_history(table_id, record_id, 0, 0));
    entries
        .into_iter()
        .map(|entry| HistorySnap {
            field: entry.field_id.map(|id| names.any_field.get(&id).cloned().unwrap_or_default()),
            action: entry.action,
            before: labels.values(&entry.before),
            after: labels.values(&entry.after),
        })
        .collect()
}

fn snapshot(file: &impl Reads, labels: &Labels, with_history: bool) -> Snapshot {
    let names = names(file);
    let mut tables = Vec::new();
    for table in ok(file.list_tables()) {
        let live: HashSet<i64> = table.fields.iter().map(|field| field.id).collect();
        let fields = table
            .fields
            .iter()
            .map(|field| FieldSnap {
                name: field.name.clone(),
                title: field.title.clone(),
                field_type: field.field_type.clone(),
                required: field.required,
                unique: field.unique,
                readonly: field.readonly,
                is_primary: field.is_primary,
                options: options_snap(&field.options, &names, labels),
                formula: field.formula.clone(),
                ai_prompt: field.ai_prompt.clone(),
                meta: Value::Object(field.meta.clone()),
            })
            .collect();
        let views = table
            .views
            .iter()
            .map(|view| {
                let mut fields: Vec<_> = ok(file.list_view_fields(view.id))
                    .into_iter()
                    .filter(|layout| live.contains(&layout.field_id))
                    .map(|layout| {
                        (
                            names.fields.get(&layout.field_id).cloned().unwrap_or_default(),
                            layout.visible,
                            layout.width,
                            layout.position,
                            layout.frozen,
                        )
                    })
                    .collect();
                fields.sort();
                ViewSnap {
                    title: view.title.clone(),
                    view_type: view.view_type.clone(),
                    locked: view.locked,
                    config: Value::Object(view.config.clone()),
                    fields,
                }
            })
            .collect();
        let records = ok(file.list_records(table.id))
            .into_iter()
            .map(|record| {
                let links = table
                    .fields
                    .iter()
                    .filter(|field| field.field_type == "linkToRecord")
                    .map(|field| {
                        let refs = ok(file.list_record_links(table.id, record.id, field.id))
                            .into_iter()
                            .map(|link| (labels.of(&link.row_key), link.display))
                            .collect();
                        (field.name.clone(), refs)
                    })
                    .collect();
                let history = if with_history { history_snap(file, table.id, record.id, &names, labels) } else { Vec::new() };
                RecordSnap { key: labels.of(&record.row_key), values: labels.values(&Value::Object(record.values)), links, history }
            })
            .collect();
        tables.push(TableSnap {
            primary: table.primary_field_id.and_then(|id| names.fields.get(&id).cloned()),
            name: table.name,
            title: table.title,
            description: table.description,
            meta: Value::Object(table.meta),
            fields,
            views,
            records,
        });
    }
    let mut deleted = BTreeMap::new();
    if with_history {
        // Every record that had a row and is deleted, with the table it was last in.
        let rows: Vec<(i64, i64, String)> = file.with_index(|index| {
            (1..=i64::try_from(index.record_ids().len()).unwrap_or(i64::MAX))
                .filter(|id| index.record(*id).is_none())
                .filter_map(|id| Some((id, index.gone_record_table(id)?, index.record_ids().object(id)?.to_string())))
                .collect()
        });
        for (id, table_id, key) in rows {
            deleted.insert(labels.of(&key), history_snap(file, table_id, id, &names, labels));
        }
    }
    Snapshot { title: file.title(), tables, deleted }
}

/// Panics with the first lines where the two snapshots differ.
fn assert_same(left: &Snapshot, right: &Snapshot, context: &str) {
    if left == right {
        return;
    }
    let left = format!("{left:#?}");
    let right = format!("{right:#?}");
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();
    let first = left_lines.iter().zip(&right_lines).position(|(a, b)| a != b).unwrap_or_else(|| left_lines.len().min(right_lines.len()));
    let from = first.saturating_sub(25);
    let excerpt = |lines: &[&str]| lines.iter().skip(from).take(40).copied().collect::<Vec<_>>().join("\n");
    panic!("{context}: snapshots differ at line {first}\n--- left ---\n{}\n--- right ---\n{}", excerpt(&left_lines), excerpt(&right_lines));
}

/// A line of [`index::dump`] with the ids of link rows taken out: a link line's own id, and the
/// lists of link ids by source and by target (their lengths kept).
fn without_link_id(line: &str) -> String {
    if let Some(rest) = line.strip_prefix("link ") {
        return format!("link {}", rest.split_once(' ').map_or("", |(_, rest)| rest));
    }
    if line.starts_with("links ")
        && let Some((head, ids)) = line.split_once('[')
    {
        return format!("{head}{} links", ids.split(',').filter(|id| !id.trim().trim_end_matches(']').is_empty()).count());
    }
    line.to_owned()
}

/// Integer ids of the index's live rows by object id: tables, fields, views, records, and links.
fn projected_ids(file: &Projected) -> BTreeMap<String, i64> {
    index_ids(&file.index.borrow())
}

fn index_ids(index: &Index) -> BTreeMap<String, i64> {
    let mut ids = BTreeMap::new();
    for table in index.tables() {
        ids.insert(format!("kition_tables:{}", table.object), table.id);
        for field in index.fields(table.id) {
            ids.insert(format!("kition_fields:{}", field.object), field.id());
        }
        for view in index.views(table.id) {
            ids.insert(format!("kition_views:{}", view.object), view.id);
        }
    }
    for link in index.links() {
        ids.insert(format!("kition_record_links:{}", link.object), link.id);
    }
    for record in index.live_records() {
        ids.insert(format!("kition_records:{}", record.key), record.id);
    }
    ids
}

// ---------------------------------------------------------------------------
// The twin: one legacy file and one projected KDM state, driven by the same operations.

const STORED: [&str; 5] = ["text", "longText", "number", "checkbox", "singleSelect"];
const TABLE_TITLES: [&str; 4] = ["Tasks", "People", "Tasks", "Projects"];
const FIELD_TITLES: [&str; 5] = ["Status", "Score", "Owner", "Due", "Status"];
const AGGREGATIONS: [&str; 8] = ["count", "sum", "avg", "max", "min", "and", "or", "concat"];

#[derive(Debug, Clone)]
enum Opts {
    None,
    Select,
    Link { target_table: String, single: bool },
    Lookup { link_field: String, target_table: String, target_field: String, concat: bool },
    Rollup { link_field: String, target_table: String, target_field: Option<String>, aggregation: String },
}

#[derive(Debug, Clone)]
enum Op {
    CreateTable {
        title: String,
        custom: bool,
    },
    UpdateTable {
        table: String,
        title: Option<String>,
        description: Option<String>,
        meta: Option<Value>,
        primary: Option<String>,
    },
    DeleteTable {
        table: String,
    },
    CreateField {
        table: String,
        title: String,
        field_type: String,
        options: Opts,
        formula: String,
        after: Option<String>,
    },
    UpdateField {
        table: String,
        field: String,
        title: Option<String>,
        field_type: Option<String>,
        formula: Option<String>,
        options: Option<Opts>,
        primary: bool,
    },
    DeleteField {
        table: String,
        field: String,
    },
    CreateView {
        table: String,
        title: String,
        view_type: String,
        config: Value,
    },
    UpdateView {
        table: String,
        view: usize,
        title: Option<String>,
        view_type: Option<String>,
        config: Option<Value>,
    },
    DeleteView {
        table: String,
        view: usize,
    },
    ViewWidth {
        table: String,
        view: usize,
        field: String,
        width: i64,
    },
    ViewHidden {
        table: String,
        view: usize,
        field: String,
        hidden: bool,
    },
    CreateRecord {
        table: String,
        values: Map<String, Value>,
    },
    UpdateRecord {
        table: String,
        record: usize,
        values: Map<String, Value>,
    },
    DeleteRecord {
        table: String,
        record: usize,
    },
    MoveRecord {
        table: String,
        record: usize,
    },
    ReplaceLinks {
        table: String,
        record: usize,
        field: String,
        targets: Vec<usize>,
    },
}

/// A legacy table with its records' labels in order.
struct TableState {
    table: Table,
    records: Vec<usize>,
}

struct Twin {
    legacy: TableFile,
    proj: Projected,
    kdm_state: KdmState,
    base: ObjectId,
    /// `(legacy row key, model row key)` per record, by label index.
    keys: Vec<(String, String)>,
    clock: i64,
}

fn pick<'a, T>(rng: &mut Rng, items: &'a [T]) -> Option<&'a T> {
    if items.is_empty() { None } else { items.get(rng.below(items.len())) }
}

fn coin(rng: &mut Rng, percent: usize) -> bool {
    rng.below(100) < percent
}

fn is_stored(field: &Field) -> bool {
    STORED.contains(&field.field_type.as_str())
}

fn value_for(rng: &mut Rng, field: &Field) -> Value {
    if field.required {
        return json!(format!("n{}", rng.below(4)));
    }
    match field.field_type.as_str() {
        "number" => json!(rng.below(6)),
        "checkbox" => json!(rng.below(2) == 1),
        "singleSelect" => json!(["a", "b", "c"][rng.below(3)]),
        _ => json!(format!("v{}", rng.below(4))),
    }
}

impl Twin {
    fn new(dir: &Path) -> Self {
        let legacy = new_file(dir, "legacy.ktable");
        let proj = new_projected(dir, "proj.ktable");
        let mut kdm_state = new_kdm_state(1);
        let base = base_in(&mut kdm_state);
        let mut twin = Self { legacy, proj, kdm_state, base, keys: Vec::new(), clock: 1_000 };
        twin.project();
        twin
    }

    fn project(&mut self) -> TableChange {
        self.clock += 1;
        project_into(&self.proj, &mut self.kdm_state, "user:test", self.clock)
    }

    fn write<R>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<R>) -> R {
        let out = write(&mut self.kdm_state, f);
        self.project();
        out
    }

    /// Writes and projects like [`Twin::write`], unless the model refuses a circular reference
    /// (which legacy accepts): then nothing is applied and the operation is skipped.
    fn try_write(&mut self, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<()>) -> bool {
        match model::transact(&mut self.kdm_state, &person(), f) {
            Err(kition_table_file::TableFileError::Invalid(message)) if message.starts_with("circular reference") => false,
            other => {
                ok(other);
                self.project();
                true
            }
        }
    }

    fn legacy_labels(&self) -> Labels {
        Labels(self.keys.iter().enumerate().map(|(index, (key, _))| (key.clone(), format!("r{index}"))).collect())
    }

    fn model_labels(&self) -> Labels {
        Labels(self.keys.iter().enumerate().map(|(index, (_, key))| (key.clone(), format!("r{index}"))).collect())
    }

    fn check(&self, context: &str) {
        let legacy = snapshot(&self.legacy, &self.legacy_labels(), true);
        let projected = snapshot(&self.proj, &self.model_labels(), true);
        assert_same(&legacy, &projected, context);
    }

    // Legacy lookups.

    fn l_table(&self, name: &str) -> Table {
        some(ok(self.legacy.list_tables()).into_iter().find(|table| table.name == name), name)
    }

    fn l_field(&self, table: &str, name: &str) -> Field {
        some(self.l_table(table).fields.into_iter().find(|field| field.name == name), name)
    }

    fn l_record(&self, table_id: i64, index: usize) -> i64 {
        let key = &nth(&self.keys, index).0;
        some(ok(self.legacy.list_records(table_id)).into_iter().find(|record| &record.row_key == key), key).id
    }

    fn l_options(&self, table: &str, options: &Opts) -> Value {
        match options {
            Opts::None => Value::Null,
            Opts::Select => json!({ "choices": ["a", "b", "c"] }),
            Opts::Link { target_table, single } => {
                let mut out = json!({ "targetTable": self.l_table(target_table).id });
                if *single {
                    out["allowMultiple"] = json!(false);
                }
                out
            }
            Opts::Lookup { link_field, target_table, target_field, concat } => {
                let mut out = json!({
                    "linkField": self.l_field(table, link_field).id,
                    "targetField": self.l_field(target_table, target_field).id,
                });
                if *concat {
                    out["multiValueMode"] = json!("concat");
                }
                out
            }
            Opts::Rollup { link_field, target_table, target_field, aggregation } => {
                let mut out = json!({
                    "linkField": self.l_field(table, link_field).id,
                    "aggregation": aggregation,
                });
                if let Some(target) = target_field {
                    out["targetField"] = json!(self.l_field(target_table, target).id);
                }
                out
            }
        }
    }

    // Model lookups.

    fn m_table(&self, name: &str) -> ObjectId {
        let view = ModelView::new(&self.kdm_state);
        some(ok(view.tables()).into_iter().find(|table| ok(view.table(table)).name == name), name)
    }

    fn m_field(&self, table: &str, name: &str) -> ObjectId {
        let view = ModelView::new(&self.kdm_state);
        some(ok(view.field_by_name(&self.m_table(table), name)), name)
    }

    fn m_field_index(&self, table: &str, name: &str) -> usize {
        let view = ModelView::new(&self.kdm_state);
        let fields = ok(view.fields(&self.m_table(table)));
        some(fields.iter().position(|field| field.name == name), name)
    }

    fn m_view(&self, table: &str, index: usize) -> ObjectId {
        let view = ModelView::new(&self.kdm_state);
        nth(&ok(view.views(&self.m_table(table))), index).id
    }

    fn m_record(&self, index: usize) -> ObjectId {
        ObjectId::from_string(nth(&self.keys, index).1)
    }

    fn m_cells(&self, table: &str, values: &Map<String, Value>) -> Map<String, Value> {
        values.iter().map(|(name, value)| (self.m_field(table, name).to_string(), value.clone())).collect()
    }

    fn m_options(&self, table: &str, options: &Opts) -> Value {
        match options {
            Opts::None => Value::Null,
            Opts::Select => json!({ "choices": ["a", "b", "c"] }),
            Opts::Link { target_table, single } => {
                let mut out = json!({ "targetTable": self.m_table(target_table).as_str() });
                if *single {
                    out["allowMultiple"] = json!(false);
                }
                out
            }
            Opts::Lookup { link_field, target_table, target_field, concat } => {
                let mut out = json!({
                    "linkField": self.m_field(table, link_field).as_str(),
                    "targetField": self.m_field(target_table, target_field).as_str(),
                });
                if *concat {
                    out["multiValueMode"] = json!("concat");
                }
                out
            }
            Opts::Rollup { link_field, target_table, target_field, aggregation } => {
                let mut out = json!({
                    "linkField": self.m_field(table, link_field).as_str(),
                    "aggregation": aggregation,
                });
                if let Some(target) = target_field {
                    out["targetField"] = json!(self.m_field(target_table, target).as_str());
                }
                out
            }
        }
    }

    /// Re-saves every legacy record until no derived value changes (at most eight passes).
    fn refresh_legacy(&mut self) {
        let values = |legacy: &TableFile| -> Vec<Value> {
            ok(legacy.list_tables()).iter().flat_map(|table| ok(legacy.list_records(table.id))).map(|record| Value::Object(record.values)).collect()
        };
        let mut before = values(&self.legacy);
        for _ in 0..8 {
            for table in ok(self.legacy.list_tables()) {
                for record in ok(self.legacy.list_records(table.id)) {
                    ok(self.legacy.update_record(table.id, record.id, &Map::new(), None));
                }
            }
            let after = values(&self.legacy);
            if after == before {
                return;
            }
            before = after;
        }
    }

    fn apply(&mut self, op: &Op) {
        match op {
            Op::CreateTable { title, custom } => {
                let spec = if *custom {
                    TableSpec {
                        title: title.clone(),
                        fields: vec![primary("Title"), field("Count", "number"), field("Done", "checkbox")],
                        views: vec![
                            ViewSpec { title: "Grid".into(), view_type: "grid".into(), config: Value::Null },
                            ViewSpec { title: "Board".into(), view_type: "kanban".into(), config: json!({ "groupBy": "done" }) },
                        ],
                        ..TableSpec::default()
                    }
                } else {
                    table_spec(title, Vec::new())
                };
                ok(self.legacy.create_table(&spec));
                let base = self.base.clone();
                self.write(|tx| model::create_table(tx, &base, &spec, None));
            }
            Op::UpdateTable { table, title, description, meta, primary } => {
                let legacy = self.l_table(table);
                let patch = TablePatch { title: title.clone(), description: description.clone(), meta: meta.clone(), primary_field_id: None };
                let l_patch = TablePatch { primary_field_id: primary.as_ref().map(|name| self.l_field(table, name).id), ..patch.clone() };
                let m_table = self.m_table(table);
                let m_primary = primary.as_ref().map(|name| self.m_field(table, name));
                ok(self.legacy.update_table(legacy.id, &l_patch));
                self.write(|tx| model::update_table(tx, &m_table, &patch, m_primary.as_ref()));
            }
            Op::DeleteTable { table } => {
                let legacy = self.l_table(table);
                let m_table = self.m_table(table);
                ok(self.legacy.delete_table(legacy.id));
                let base = self.base.clone();
                self.write(|tx| model::delete_table(tx, &base, &m_table));
            }
            Op::CreateField { table, title, field_type, options, formula, after } => {
                let legacy = self.l_table(table);
                let spec = FieldSpec { formula: formula.clone(), ..field(title, field_type) };
                let l_spec = FieldSpec {
                    options: self.l_options(table, options),
                    order: after.as_ref().map(|name| self.l_field(table, name).order + 1),
                    ..spec.clone()
                };
                let m_spec = FieldSpec {
                    options: self.m_options(table, options),
                    order: after.as_ref().map(|name| i64::try_from(self.m_field_index(table, name)).unwrap_or(0) + 2),
                    ..spec
                };
                let m_table = self.m_table(table);
                if !self.try_write(|tx| model::create_field(tx, &m_table, &m_spec).map(|_| ())) {
                    return;
                }
                ok(self.legacy.create_field(legacy.id, &l_spec));
            }
            Op::UpdateField { table, field: name, title, field_type, formula, options, primary } => {
                let legacy = self.l_field(table, name);
                let patch = FieldPatch {
                    title: title.clone(),
                    field_type: field_type.clone(),
                    formula: formula.clone(),
                    is_primary: primary.then_some(true),
                    ..FieldPatch::default()
                };
                let l_patch = FieldPatch { options: options.as_ref().map(|options| self.l_options(table, options)), ..patch.clone() };
                let m_patch = FieldPatch { options: options.as_ref().map(|options| self.m_options(table, options)), ..patch };
                let m_field = self.m_field(table, name);
                // What a file's update reads first: the field's prompt and its cells' long texts.
                let records = ok(ModelView::new(&self.kdm_state).record_ids(&self.m_table(table)));
                let mut texts = Texts::of_records(&self.kdm_state, &records);
                texts.read(&self.kdm_state, &m_field, "aiPrompt");
                if !self.try_write(|tx| model::update_field_known(tx, &m_field, &m_patch, &texts)) {
                    return;
                }
                ok(self.legacy.update_field(legacy.table_id, legacy.id, &l_patch));
            }
            Op::DeleteField { table, field: name } => {
                let legacy = self.l_field(table, name);
                let m_table = self.m_table(table);
                let m_field = self.m_field(table, name);
                ok(self.legacy.delete_field(legacy.table_id, legacy.id));
                self.write(|tx| model::delete_field(tx, &m_table, &m_field));
            }
            Op::CreateView { table, title, view_type, config } => {
                let spec = ViewSpec { title: title.clone(), view_type: view_type.clone(), config: config.clone() };
                let legacy = self.l_table(table);
                let m_table = self.m_table(table);
                ok(self.legacy.create_view(legacy.id, &spec));
                self.write(|tx| model::create_view(tx, &m_table, &spec));
            }
            Op::UpdateView { table, view, title, view_type, config } => {
                let patch = ViewPatch { title: title.clone(), view_type: view_type.clone(), config: config.clone() };
                let legacy = self.l_table(table);
                let l_view = nth(&legacy.views, *view);
                let m_view = self.m_view(table, *view);
                ok(self.legacy.update_view(legacy.id, l_view.id, &patch));
                self.write(|tx| model::update_view(tx, &m_view, &patch));
            }
            Op::DeleteView { table, view } => {
                let legacy = self.l_table(table);
                let l_view = nth(&legacy.views, *view);
                let m_table = self.m_table(table);
                let m_view = self.m_view(table, *view);
                ok(self.legacy.delete_view(legacy.id, l_view.id));
                self.write(|tx| model::delete_view(tx, &m_table, &m_view));
            }
            Op::ViewWidth { table, view, field: name, width } => {
                let legacy = self.l_table(table);
                let l_view = nth(&legacy.views, *view);
                let l_field = self.l_field(table, name);
                let m_view = self.m_view(table, *view);
                let m_field = self.m_field(table, name);
                ok(self.legacy.upsert_view_field(l_view.id, l_field.id, &ViewFieldPatch { width: Some(*width), ..ViewFieldPatch::default() }));
                self.write(|tx| model::set_view_width(tx, &m_view, &m_field, *width));
            }
            Op::ViewHidden { table, view, field: name, hidden } => {
                let legacy = self.l_table(table);
                let l_view = nth(&legacy.views, *view);
                let l_field = self.l_field(table, name);
                let m_view = self.m_view(table, *view);
                let m_field = self.m_field(table, name);
                ok(self.legacy.upsert_view_field(l_view.id, l_field.id, &ViewFieldPatch { visible: Some(!hidden), ..ViewFieldPatch::default() }));
                self.write(|tx| model::set_view_hidden(tx, &m_view, &m_field, *hidden));
            }
            Op::CreateRecord { table, values } => {
                let legacy = self.l_table(table);
                let m_table = self.m_table(table);
                let cells = self.m_cells(table, values);
                let record = ok(self.legacy.create_record(legacy.id, values));
                let now = self.clock;
                let ids = self.write(|tx| model::create_records(tx, &m_table, None, &[cells], now, "user:test"));
                self.keys.push((record.row_key, nth(&ids, 0).to_string()));
            }
            Op::UpdateRecord { table, record, values } => {
                let legacy = self.l_table(table);
                let l_record = self.l_record(legacy.id, *record);
                let m_table = self.m_table(table);
                let m_record = self.m_record(*record);
                let cells = self.m_cells(table, values);
                ok(self.legacy.update_record(legacy.id, l_record, values, None));
                self.write(|tx| model::set_cells(tx, &m_table, &m_record, &cells));
            }
            Op::DeleteRecord { table, record } => {
                let legacy = self.l_table(table);
                let l_record = self.l_record(legacy.id, *record);
                let m_table = self.m_table(table);
                let m_record = self.m_record(*record);
                ok(self.legacy.delete_record(legacy.id, l_record));
                self.write(|tx| model::delete_records(tx, &m_table, &[m_record]).map(|_| ()));
            }
            Op::MoveRecord { table, record } => {
                let legacy = self.l_table(table);
                let l_record = self.l_record(legacy.id, *record);
                let last = ok(self.legacy.list_records(legacy.id)).iter().map(|record| record.order).max().unwrap_or(0);
                let m_table = self.m_table(table);
                let m_record = self.m_record(*record);
                ok(self.legacy.update_record(legacy.id, l_record, &Map::new(), Some(last + 1)));
                self.write(|tx| model::move_records(tx, &m_table, &[m_record], None));
            }
            Op::ReplaceLinks { table, record, field: name, targets } => {
                let legacy = self.l_table(table);
                let l_record = self.l_record(legacy.id, *record);
                let l_field = self.l_field(table, name);
                let l_targets: Vec<String> = targets.iter().map(|index| nth(&self.keys, *index).0).collect();
                let m_record = self.m_record(*record);
                let m_field = self.m_field(table, name);
                let m_targets: Vec<ObjectId> = targets.iter().map(|index| self.m_record(*index)).collect();
                ok(self.legacy.replace_record_links(legacy.id, l_record, l_field.id, &l_targets));
                self.write(|tx| model::replace_links(tx, &m_record, &m_field, &m_targets));
            }
        }
        self.refresh_legacy();
    }

    // Generation, from the legacy file's state.

    fn state(&self) -> Vec<TableState> {
        let labels: HashMap<&str, usize> = self.keys.iter().enumerate().map(|(index, (key, _))| (key.as_str(), index)).collect();
        ok(self.legacy.list_tables())
            .into_iter()
            .map(|table| TableState {
                records: ok(self.legacy.list_records(table.id)).iter().filter_map(|record| labels.get(record.row_key.as_str()).copied()).collect(),
                table,
            })
            .collect()
    }

    fn generate(&self, rng: &mut Rng) -> Option<Op> {
        const KINDS: [usize; 44] = [
            0, 0, 1, 2, 3, 3, 3, 3, 3, 4, 4, 5, 6, 7, 8, 9, 10, 11, 11, 11, 11, 11, 11, 12, 12, 12, 12, 12, 12, 13, 13, 14, 15, 15, 15, 15, 15, 15,
            16, 16, 16, 16, 16, 16,
        ];
        let state = self.state();
        let names: Vec<&str> = state.iter().map(|s| s.table.name.as_str()).collect();
        let kind = *pick(rng, &KINDS)?;
        let linking: Vec<&TableState> = state.iter().filter(|s| s.table.fields.iter().any(|field| field.field_type == "linkToRecord")).collect();
        let current = if kind >= 15 { *pick(rng, &linking)? } else { pick(rng, &state)? };
        let table = current.table.name.clone();
        let fields = &current.table.fields;
        let stored: Vec<&Field> = fields.iter().filter(|field| is_stored(field)).collect();
        let field_target = |table: &Table, field: &Field| -> Option<String> {
            let id = field.options.get("targetTable")?.as_i64()?;
            let _ = table;
            state.iter().find(|s| s.table.id == id).map(|s| s.table.name.clone())
        };
        let links: Vec<(&Field, String)> = fields
            .iter()
            .filter(|field| field.field_type == "linkToRecord")
            .filter_map(|field| Some((field, field_target(&current.table, field)?)))
            .collect();
        let state_of = |name: &str| state.iter().find(|s| s.table.name == name);
        let lookup_targets = |target: &str| -> Vec<String> {
            state_of(target)
                .map(|s| {
                    s.table.fields.iter().filter(|field| is_stored(field) || field.field_type == "formula").map(|field| field.name.clone()).collect()
                })
                .unwrap_or_default()
        };
        let formula = |rng: &mut Rng| -> String {
            let names: Vec<&str> = stored.iter().map(|field| field.name.as_str()).collect();
            let a = pick(rng, &names).copied().unwrap_or("title");
            let b = pick(rng, &names).copied().unwrap_or("title");
            match rng.below(6) {
                0 => format!("{{{a}}} + 1"),
                1 => format!("concat({{{a}}}, '-', {{{b}}})"),
                2 => format!("upper({{{a}}})"),
                3 => format!("if({{{a}}}, 'y', 'n')"),
                4 => "1 +".to_owned(),
                _ => format!("len({{{b}}}) * 2"),
            }
        };
        let lookup_opts = |rng: &mut Rng| -> Option<Opts> {
            let (link, target) = pick(rng, &links)?;
            let target_field = pick(rng, &lookup_targets(target))?.clone();
            Some(Opts::Lookup { link_field: link.name.clone(), target_table: target.clone(), target_field, concat: coin(rng, 40) })
        };
        let rollup_opts = |rng: &mut Rng| -> Option<Opts> {
            let (link, target) = pick(rng, &links)?;
            let (target_field, aggregation) = if coin(rng, 70) {
                (Some(pick(rng, &lookup_targets(target))?.clone()), pick(rng, &AGGREGATIONS)?.to_string())
            } else {
                (None, "count".to_owned())
            };
            Some(Opts::Rollup { link_field: link.name.clone(), target_table: target.clone(), target_field, aggregation })
        };
        let view_count = current.table.views.len();
        let op = match kind {
            0 if state.len() < 4 => Op::CreateTable { title: pick(rng, &TABLE_TITLES)?.to_string(), custom: coin(rng, 50) },
            1 => {
                let text: Vec<&Field> = fields.iter().filter(|field| field.field_type == "text").collect();
                Op::UpdateTable {
                    table,
                    title: coin(rng, 50).then(|| format!("T{}", rng.below(5))),
                    description: coin(rng, 30).then(|| format!("d{}", rng.below(3))),
                    meta: coin(rng, 30).then(|| if coin(rng, 30) { Value::Null } else { json!({ "icon": rng.below(3) }) }),
                    primary: if coin(rng, 40) { pick(rng, &text).map(|field| field.name.clone()) } else { None },
                }
            }
            2 => {
                let linked = state.iter().any(|other| {
                    other.table.name != table
                        && other.table.fields.iter().any(|field| {
                            field.field_type == "linkToRecord" && field.options.get("targetTable").and_then(Value::as_i64) == Some(current.table.id)
                        })
                });
                if linked || state.len() < 2 {
                    return None;
                }
                Op::DeleteTable { table }
            }
            3 if fields.len() < 10 => {
                let after = if coin(rng, 30) { pick(rng, fields).map(|field| field.name.clone()) } else { None };
                let title = pick(rng, &FIELD_TITLES)?.to_string();
                let (field_type, options, formula) = match rng.below(10) {
                    0 | 1 => (pick(rng, &STORED)?.to_string(), Opts::None, String::new()),
                    2 => ("singleSelect".to_owned(), Opts::Select, String::new()),
                    3 => ("formula".to_owned(), Opts::None, formula(rng)),
                    4..=6 => {
                        ("linkToRecord".to_owned(), Opts::Link { target_table: pick(rng, &names)?.to_string(), single: coin(rng, 30) }, String::new())
                    }
                    7 | 8 => ("lookup".to_owned(), lookup_opts(rng)?, String::new()),
                    _ => ("rollup".to_owned(), rollup_opts(rng)?, String::new()),
                };
                Op::CreateField { table, title, field_type, options, formula, after }
            }
            4 => {
                let target = pick(rng, fields)?;
                let mut op = Op::UpdateField {
                    table: table.clone(),
                    field: target.name.clone(),
                    title: coin(rng, 40).then(|| format!("F{}", rng.below(5))),
                    field_type: None,
                    formula: None,
                    options: None,
                    primary: false,
                };
                if let Op::UpdateField { field_type, formula: new_formula, options, primary, .. } = &mut op {
                    match target.field_type.as_str() {
                        kind if STORED.contains(&kind) => {
                            if coin(rng, 50) {
                                *field_type = Some(pick(rng, &STORED)?.to_string());
                            } else if kind == "text" && !target.is_primary {
                                *primary = true;
                            }
                        }
                        "formula" => *new_formula = Some(formula(rng)),
                        "lookup" => *options = Some(lookup_opts(rng)?),
                        "rollup" => *options = Some(rollup_opts(rng)?),
                        _ => {}
                    }
                }
                op
            }
            5 => {
                let mut used: HashSet<i64> = fields.iter().filter_map(|field| field.options.get("linkField").and_then(Value::as_i64)).collect();
                // A rollup whose target is gone aggregates whole records, which over a self-link
                // feeds on itself without end.
                used.extend(
                    state
                        .iter()
                        .flat_map(|s| &s.table.fields)
                        .filter(|field| field.field_type == "rollup")
                        .filter_map(|field| field.options.get("targetField").and_then(Value::as_i64)),
                );
                let candidates: Vec<&Field> = fields.iter().filter(|field| !field.is_primary && !used.contains(&field.id)).collect();
                Op::DeleteField { table, field: pick(rng, &candidates)?.name.clone() }
            }
            6 => Op::CreateView {
                table,
                title: format!("V{}", rng.below(3)),
                view_type: ["grid", "calendar", "kanban", "gallery", "bogus"][rng.below(5)].to_owned(),
                config: if coin(rng, 50) { json!({ "density": [{ "field": "title" }] }) } else { Value::Null },
            },
            7 if view_count > 0 => Op::UpdateView {
                table,
                view: rng.below(view_count),
                title: coin(rng, 50).then(|| format!("V{}", rng.below(3))),
                view_type: coin(rng, 30).then(|| ["grid", "calendar"][rng.below(2)].to_owned()),
                config: coin(rng, 50).then(|| json!({ "hidden": [rng.below(3)] })),
            },
            8 if view_count > 0 => Op::DeleteView { table, view: rng.below(view_count) },
            9 if view_count > 0 => Op::ViewWidth {
                table,
                view: rng.below(view_count),
                field: pick(rng, fields)?.name.clone(),
                width: i64::try_from(rng.below(1500)).unwrap_or(0),
            },
            10 if view_count > 0 => {
                Op::ViewHidden { table, view: rng.below(view_count), field: pick(rng, fields)?.name.clone(), hidden: coin(rng, 60) }
            }
            11 if current.records.len() < 12 => {
                let mut values = Map::new();
                for field in &stored {
                    if field.required || coin(rng, 50) {
                        values.insert(field.name.clone(), value_for(rng, field));
                    }
                }
                Op::CreateRecord { table, values }
            }
            12 => {
                let record = *pick(rng, &current.records)?;
                let mut values = Map::new();
                for _ in 0..=rng.below(3) {
                    let field = pick(rng, &stored)?;
                    let value = if !field.required && coin(rng, 25) { Value::Null } else { value_for(rng, field) };
                    values.insert(field.name.clone(), value);
                }
                Op::UpdateRecord { table, record, values }
            }
            13 => Op::DeleteRecord { table, record: *pick(rng, &current.records)? },
            14 => Op::MoveRecord { table, record: *pick(rng, &current.records)? },
            15 | 16 => {
                let (link, target) = pick(rng, &links)?;
                let record = *pick(rng, &current.records)?;
                let target_records = &state_of(target)?.records;
                let labels: HashMap<&str, usize> = self.keys.iter().enumerate().map(|(index, (key, _))| (key.as_str(), index)).collect();
                let existing: Vec<usize> = ok(self.legacy.list_record_links(current.table.id, self.l_record(current.table.id, record), link.id))
                    .iter()
                    .filter_map(|link| labels.get(link.row_key.as_str()).copied())
                    .collect();
                let mut targets: Vec<usize> = existing.iter().copied().filter(|_| coin(rng, 70)).collect();
                for _ in 0..rng.below(3) {
                    if let Some(new) = pick(rng, target_records)
                        && !targets.contains(new)
                        && !existing.contains(new)
                    {
                        targets.push(*new);
                    }
                }
                let single = link.options.get("allowMultiple") == Some(&Value::Bool(false));
                if single {
                    targets.truncate(1);
                }
                Op::ReplaceLinks { table, record, field: link.name.clone(), targets }
            }
            _ => return None,
        };
        Some(op)
    }
}

fn run_equivalence(seed: u64, steps: usize) {
    let dir = temp();
    let mut twin = Twin::new(dir.path());
    let mut rng = Rng::new(seed);
    twin.apply(&Op::CreateTable { title: "Tasks".into(), custom: true });
    twin.check(&format!("seed {seed}: first table"));
    for step in 0..steps {
        let Some(op) = (0..50).find_map(|_| twin.generate(&mut rng)) else {
            continue;
        };
        twin.apply(&op);
        twin.check(&format!("seed {seed} step {step}: {op:?}"));
        if std::env::var_os("KDM_PROJECT_TRACE").is_some() {
            let kind = format!("{op:?}");
            eprintln!("{}", kind.split([' ', '{']).next().unwrap_or_default());
        }
    }
    if std::env::var_os("KDM_PROJECT_TRACE").is_some() {
        let snap = snapshot(&twin.proj, &twin.model_labels(), true);
        eprintln!("{snap:#?}");
    }

    // A rebuild into an empty file shows what the incremental projection shows.
    let labels = twin.model_labels();
    let fresh = new_projected(dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &twin.kdm_state, twin.clock + 1);
    assert_same(&snapshot(&twin.proj, &labels, false), &snapshot(&fresh, &labels, false), &format!("seed {seed}: rebuild into an empty file"));

    // A rebuild in place changes nothing, ids included.
    let before = snapshot(&twin.proj, &labels, true);
    let ids = projected_ids(&twin.proj);
    rebuild_into(&twin.proj, &twin.kdm_state, twin.clock + 2);
    assert_same(&before, &snapshot(&twin.proj, &labels, true), &format!("seed {seed}: rebuild in place"));
    assert_eq!(ids, projected_ids(&twin.proj), "seed {seed}: ids after rebuild");
}

#[test]
fn projection_equals_the_legacy_write_path() {
    for seed in 1..=8 {
        run_equivalence(seed, 90);
    }
}

// ---------------------------------------------------------------------------
// Targeted behavior.

struct Linked {
    dir: tempfile::TempDir,
    file: Projected,
    kdm_state: KdmState,
    base: ObjectId,
    people: TableIds,
    tasks: TableIds,
    owner: ObjectId,
    alice: ObjectId,
    bob: ObjectId,
    task: ObjectId,
}

/// People (name) and Tasks (title, owner -> People, owner_name looking up the owner's name), with
/// one task owned by Alice, all projected.
fn linked() -> Linked {
    let dir = temp();
    let file = new_projected(dir.path(), "linked.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let people = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("People", vec![primary("Name")]), None));
    let tasks = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Tasks", vec![primary("Title")]), None));
    let owner = write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "targetTable": people.table.as_str() }), ..field("Owner", "linkToRecord") },
        )
    });
    let name = nth(&people.fields, 0);
    write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "linkField": owner.as_str(), "targetField": name.as_str() }), ..field("Owner name", "lookup") },
        )
    });
    let rows = [object(json!({ name.as_str(): "Alice" })), object(json!({ name.as_str(): "Bob" }))];
    let ids = write(&mut kdm_state, |tx| model::create_records(tx, &people.table, None, &rows, 5, "user:test"));
    let title = nth(&tasks.fields, 0);
    let task = nth(
        &write(&mut kdm_state, |tx| model::create_records(tx, &tasks.table, None, &[object(json!({ title.as_str(): "Write" }))], 6, "user:test")),
        0,
    );
    let alice = nth(&ids, 0);
    write(&mut kdm_state, |tx| model::replace_links(tx, &task, &owner, std::slice::from_ref(&alice)));
    project_into(&file, &mut kdm_state, "user:test", 10);
    Linked { dir, file, kdm_state, base, people, tasks, owner, alice, bob: nth(&ids, 1), task }
}

fn table_id(file: &impl Reads, name: &str) -> i64 {
    some(ok(file.list_tables()).into_iter().find(|table| table.name == name), name).id
}

fn record_values(file: &impl Reads, table: &str, key: &ObjectId) -> Map<String, Value> {
    some(ok(file.list_records(table_id(file, table))).into_iter().find(|record| record.row_key == key.as_str()), key.as_str()).values
}

#[test]
fn a_lookup_refreshes_when_its_target_record_changes() {
    let mut t = linked();
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("owner_name"), Some(&json!(["Alice"])));
    assert_eq!(values.get("owner"), Some(&json!([{ "rowKey": t.alice.as_str(), "display": "Alice" }])));

    let name = nth(&t.people.fields, 0);
    let alice = t.alice.clone();
    let people = t.people.table.clone();
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &people, &alice, &object(json!({ name.as_str(): "Alicia" }))));
    let change = project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("owner_name"), Some(&json!(["Alicia"])));
    assert_eq!(values.get("owner"), Some(&json!([{ "rowKey": t.alice.as_str(), "display": "Alicia" }])));
    let tasks = table_id(&t.file, "tasks");
    let people_id = table_id(&t.file, "people");
    assert!(change.records_upserted.contains(&(tasks, t.task.to_string())));
    assert!(change.records_upserted.contains(&(people_id, t.alice.to_string())));

    // Deleting the target empties the lookup and the chips.
    write(&mut t.kdm_state, |tx| model::delete_records(tx, &people, &[alice]));
    let change = project_into(&t.file, &mut t.kdm_state, "user:test", 12);
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("owner_name"), Some(&json!([])));
    assert_eq!(values.get("owner"), Some(&json!([])));
    assert_eq!(change.records_deleted, vec![(people_id, t.alice.to_string())]);
    assert!(change.records_upserted.contains(&(tasks, t.task.to_string())));
}

#[test]
fn chips_refresh_when_the_target_tables_primary_field_changes() {
    let mut t = linked();
    let people = t.people.table.clone();
    let nick = write(&mut t.kdm_state, |tx| model::create_field(tx, &people, &field("Nick", "text")));
    let alice = t.alice.clone();
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &people, &alice, &object(json!({ nick.as_str(): "Al" }))));
    project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    write(&mut t.kdm_state, |tx| model::update_table(tx, &people, &TablePatch::default(), Some(&nick)));
    project_into(&t.file, &mut t.kdm_state, "user:test", 12);
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("owner"), Some(&json!([{ "rowKey": t.alice.as_str(), "display": "Al" }])));
    let fields = ok(t.file.list_fields(table_id(&t.file, "people")));
    let flags: Vec<(&str, bool)> = fields.iter().map(|field| (field.name.as_str(), field.is_primary)).collect();
    assert_eq!(flags, vec![("name", false), ("nick", true)]);
}

#[test]
fn deleting_a_field_drops_its_values_at_once() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    let notes = write(&mut t.kdm_state, |tx| model::create_field(tx, &tasks, &field("Notes", "text")));
    let task = t.task.clone();
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &tasks, &task, &object(json!({ notes.as_str(): "x" }))));
    project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    assert_eq!(record_values(&t.file, "tasks", &t.task).get("notes"), Some(&json!("x")));

    write(&mut t.kdm_state, |tx| model::delete_field(tx, &tasks, &notes));
    let change = project_into(&t.file, &mut t.kdm_state, "user:test", 12);
    assert_eq!(record_values(&t.file, "tasks", &t.task).get("notes"), None);
    let tasks_id = table_id(&t.file, "tasks");
    assert_eq!(change.schema, vec![tasks_id]);
    assert!(change.records_upserted.contains(&(tasks_id, t.task.to_string())));
    // A new field of the same name does not see the old value.
    write(&mut t.kdm_state, |tx| model::create_field(tx, &tasks, &field("Notes", "text")));
    project_into(&t.file, &mut t.kdm_state, "user:test", 13);
    assert_eq!(record_values(&t.file, "tasks", &t.task).get("notes"), None);
}

#[test]
fn a_lookup_whose_target_field_is_deleted_is_null_even_without_links() {
    let mut t = linked();
    let people = t.people.table.clone();
    let tasks = t.tasks.table.clone();
    let owner = t.owner.clone();
    let nick = write(&mut t.kdm_state, |tx| model::create_field(tx, &people, &field("Nick", "text")));
    write(&mut t.kdm_state, |tx| {
        model::create_field(
            tx,
            &tasks,
            &FieldSpec { options: json!({ "linkField": owner.as_str(), "targetField": nick.as_str() }), ..field("Owner nick", "lookup") },
        )
    });
    let title = nth(&t.tasks.fields, 0);
    let lonely =
        nth(&write(&mut t.kdm_state, |tx| model::create_records(tx, &tasks, None, &[object(json!({ title.as_str(): "Alone" }))], 11, "")), 0);
    project_into(&t.file, &mut t.kdm_state, "", 11);
    assert_eq!(record_values(&t.file, "tasks", &lonely).get("owner_nick"), Some(&json!([])));
    write(&mut t.kdm_state, |tx| model::delete_field(tx, &people, &nick));
    let change = project_into(&t.file, &mut t.kdm_state, "", 12);
    assert_eq!(record_values(&t.file, "tasks", &lonely).get("owner_nick"), None);
    assert_eq!(record_values(&t.file, "tasks", &t.task).get("owner_nick"), None);
    let tasks_id = table_id(&t.file, "tasks");
    assert!(change.records_upserted.contains(&(tasks_id, lonely.to_string())));
}

#[test]
fn a_formula_field_computes_for_existing_records() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    write(&mut t.kdm_state, |tx| model::create_field(tx, &tasks, &FieldSpec { formula: "upper({title})".into(), ..field("Shout", "formula") }));
    project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    assert_eq!(record_values(&t.file, "tasks", &t.task).get("shout"), Some(&json!("WRITE")));
    // A formula error is a value.
    let shout = some(ok(ModelView::new(&t.kdm_state).field_by_name(&tasks, "shout")), "shout");
    write(&mut t.kdm_state, |tx| model::update_field(tx, &shout, &FieldPatch { formula: Some("1 +".into()), ..FieldPatch::default() }));
    project_into(&t.file, &mut t.kdm_state, "user:test", 12);
    let shout = record_values(&t.file, "tasks", &t.task).get("shout").and_then(Value::as_str).map(str::to_owned).unwrap_or_default();
    assert!(shout.starts_with("#ERROR: "), "{shout}");
}

#[test]
fn a_formula_reads_values_derived_after_it() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    // Placed first, so it comes before the lookup it reads.
    write(&mut t.kdm_state, |tx| {
        model::create_field(tx, &tasks, &FieldSpec { formula: "concat('by ', {owner_name})".into(), order: Some(1), ..field("Byline", "formula") })
    });
    project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("byline"), Some(&json!("by [Alice]")));
    let fresh = new_projected(t.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &t.kdm_state, 12);
    assert_same(&snapshot(&t.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "forward formula");
}

#[test]
fn history_names_the_actor_and_records_each_cell() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    let task = t.task.clone();
    let title = nth(&t.tasks.fields, 0);
    let notes = write(&mut t.kdm_state, |tx| model::create_field(tx, &tasks, &field("Notes", "text")));
    project_into(&t.file, &mut t.kdm_state, "user:test", 11);
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &tasks, &task, &object(json!({ title.as_str(): "Read", notes.as_str(): "n" }))));
    project_into(&t.file, &mut t.kdm_state, "agent:helper", 12);
    let tasks_id = table_id(&t.file, "tasks");
    let record = some(ok(t.file.list_records(tasks_id)).into_iter().find(|record| record.row_key == t.task.as_str()), "task");
    let (entries, total) = ok(t.file.list_record_history(tasks_id, record.id, 0, 0));
    assert_eq!(total, 3);
    let summary: Vec<(String, String, Value, Value, i64)> = entries
        .iter()
        .map(|entry| (entry.action.clone(), entry.actor.clone(), entry.before.clone(), entry.after.clone(), entry.created_at))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("update".into(), "agent:helper".into(), json!("Write"), json!("Read"), 12),
            ("update".into(), "agent:helper".into(), Value::Null, json!("n"), 12),
            ("create".into(), "user:test".into(), Value::Null, json!({ "title": "Write" }), 10),
        ]
    );
}

#[test]
fn table_change_reports_what_changed() {
    let mut t = linked();
    let tasks_id = table_id(&t.file, "tasks");
    let people_id = table_id(&t.file, "people");
    let tasks = t.tasks.table.clone();
    let people = t.people.table.clone();

    // A table title.
    write(&mut t.kdm_state, |tx| model::update_table(tx, &tasks, &TablePatch { title: Some("Todo".into()), ..TablePatch::default() }, None));
    let change = project_into(&t.file, &mut t.kdm_state, "", 11);
    assert_eq!(change, TableChange { tables: vec![tasks_id], ..TableChange::default() });

    // A view width.
    let view = nth(&t.tasks.views, 0);
    let title = nth(&t.tasks.fields, 0);
    write(&mut t.kdm_state, |tx| model::set_view_width(tx, &view, &title, 300));
    let change = project_into(&t.file, &mut t.kdm_state, "", 12);
    let view_id = ok(t.file.list_tables()).into_iter().find(|table| table.id == tasks_id).map(|table| nth(&table.views, 0).id).unwrap_or_default();
    assert_eq!(change, TableChange { views: vec![view_id], ..TableChange::default() });
    let layout = ok(t.file.list_view_fields(view_id));
    assert_eq!(layout.len(), 1);
    assert_eq!(nth(&layout, 0).width, 300);
    assert!(nth(&layout, 0).visible);

    // A record move.
    let bob = t.bob.clone();
    let alice = t.alice.clone();
    write(&mut t.kdm_state, |tx| model::move_records(tx, &people, &[bob], Some(&alice)));
    let change = project_into(&t.file, &mut t.kdm_state, "", 13);
    assert_eq!(change.records_reordered, vec![people_id]);
    // The table's list changed, not its row.
    assert!(change.tables.is_empty());
    let order: Vec<(String, i64)> = ok(t.file.list_records(people_id)).into_iter().map(|record| (record.row_key, record.order)).collect();
    assert_eq!(order, vec![(t.bob.to_string(), 1), (t.alice.to_string(), 2)]);

    // A field.
    write(&mut t.kdm_state, |tx| model::create_field(tx, &people, &field("Age", "number")));
    let change = project_into(&t.file, &mut t.kdm_state, "", 14);
    assert_eq!(change.schema, vec![people_id]);
    assert!(!change.dashboards);

    // Nothing.
    let change = project_into(&t.file, &mut t.kdm_state, "", 15);
    assert_eq!(change, TableChange::default());
}

#[test]
fn dashboards_are_reported_but_not_projected() {
    let mut t = linked();
    let base = t.base.clone();
    let tasks = t.tasks.table.clone();
    let dashboard =
        write(&mut t.kdm_state, |tx| model::upsert_dashboard(tx, &base, None, "Board", json!({ "sourceTable": tasks.as_str() }), &Map::new()));
    let change = project_into(&t.file, &mut t.kdm_state, "", 11);
    assert!(change.dashboards);
    assert!(change.tables.is_empty());
    write(&mut t.kdm_state, |tx| model::delete_dashboard(tx, &base, &dashboard));
    assert!(project_into(&t.file, &mut t.kdm_state, "", 12).dashboards);
    // A table change alone is not a dashboard change.
    write(&mut t.kdm_state, |tx| model::create_table(tx, &base, &table_spec("More", Vec::new()), None));
    assert!(!project_into(&t.file, &mut t.kdm_state, "", 13).dashboards);
}

#[test]
fn deleting_a_table_deletes_its_rows() {
    let mut t = linked();
    let base = t.base.clone();
    let tasks = t.tasks.table.clone();
    let tasks_id = table_id(&t.file, "tasks");
    write(&mut t.kdm_state, |tx| model::delete_table(tx, &base, &tasks));
    let change = project_into(&t.file, &mut t.kdm_state, "", 11);
    assert_eq!(change.tables, vec![tasks_id]);
    assert_eq!(change.records_deleted, vec![(tasks_id, t.task.to_string())]);
    let names: Vec<String> = ok(t.file.list_tables()).into_iter().map(|table| table.name).collect();
    assert_eq!(names, vec!["people".to_owned()]);
    assert_eq!(ok(t.file.count_records(tasks_id)), 0);
    let live = t.file.index.borrow().fields(tasks_id).count();
    assert_eq!(live, 0);
    let links = t.file.index.borrow().links().count();
    assert_eq!(links, 0);
}

#[test]
fn undo_of_a_delete_restores_the_same_rows() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    let task = t.task.clone();
    let before = projected_ids(&t.file);
    write(&mut t.kdm_state, |tx| model::delete_records(tx, &tasks, &[task]));
    project_into(&t.file, &mut t.kdm_state, "", 11);
    assert!(ok(t.kdm_state.undo()).is_done());
    project_into(&t.file, &mut t.kdm_state, "", 12);
    assert_eq!(projected_ids(&t.file).get(&format!("kition_records:{}", t.task)), before.get(&format!("kition_records:{}", t.task)));
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("title"), Some(&json!("Write")));
    assert_eq!(values.get("owner_name"), Some(&json!(["Alice"])));
    let fresh = new_projected(t.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &t.kdm_state, 13);
    assert_same(&snapshot(&t.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "undo");
}

#[test]
fn rebuild_keeps_ids_and_equals_the_incremental_projection() {
    let mut t = linked();
    // The index as it is now, before the writes below: it will miss them.
    let stale = t.file.index.borrow().clone();
    let people = t.people.table.clone();
    let rows: Vec<Map<String, Value>> = (0..20).map(|index| object(json!({ nth(&t.people.fields, 0).as_str(): format!("p{index}") }))).collect();
    let added = write(&mut t.kdm_state, |tx| model::create_records(tx, &people, None, &rows, 20, "user:test"));
    let task = t.task.clone();
    let owner = t.owner.clone();
    write(&mut t.kdm_state, |tx| model::replace_links(tx, &task, &owner, &[nth(&added, 3), nth(&added, 1)]));
    project_into(&t.file, &mut t.kdm_state, "", 11);
    let ids = projected_ids(&t.file);
    let before = snapshot(&t.file, &Labels::identity(), true);
    rebuild_into(&t.file, &t.kdm_state, 12);
    assert_eq!(ids, projected_ids(&t.file));
    assert_same(&before, &snapshot(&t.file, &Labels::identity(), true), "rebuild in place");
    let fresh = new_projected(t.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &t.kdm_state, 13);
    assert_same(&snapshot(&t.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "rebuild into an empty file");
    // Applying the whole KDM state also repairs an index that missed writes.
    let missed = Projected {
        index: RefCell::new(stale),
        session: RefCell::new(t.file.session.borrow().clone()),
        applied: RefCell::new(true),
        title: RefCell::new(t.file.title.borrow().clone()),
        document_id: t.file.document_id.clone(),
        recomputed: std::cell::Cell::new(0),
    };
    rebuild_both(&missed, &t.kdm_state, 14);
    assert_same(&before, &snapshot(&missed, &Labels::identity(), true), "rebuild repairs");
    // The repaired index holds what the index applied write by write holds, but for the ids of
    // the link rows written again (a link shown again gets a new row).
    let without_link_ids = |dump: String| -> Vec<String> { dump.lines().map(without_link_id).collect() };
    assert_eq!(
        without_link_ids(index::dump(&missed.index.borrow())),
        without_link_ids(index::dump(&t.file.index.borrow())),
        "rebuild repairs the index"
    );
}

#[test]
fn an_import_projects_like_a_rebuild() {
    let mut t = linked();
    let people = t.people.table.clone();
    let tasks = t.tasks.table.clone();
    let name = nth(&t.people.fields, 0);
    let title = nth(&t.tasks.fields, 0);
    let owner = t.owner.clone();
    let (task, bob, alice) = (t.task.clone(), t.bob.clone(), t.alice.clone());

    // Here: a cell, a new person, and Alice's rename.
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &tasks, &task, &object(json!({ title.as_str(): "Here" }))));
    write(&mut t.kdm_state, |tx| model::create_records(tx, &people, None, &[object(json!({ name.as_str(): "Cy" }))], 30, ""));
    write(&mut t.kdm_state, |tx| model::set_cells(tx, &people, &alice, &object(json!({ name.as_str(): "Ali" }))));
    project_into(&t.file, &mut t.kdm_state, "", 11);

    // Another KDM state of the document, on its line of changes from here on.
    let mut other = ok(KdmState::load(schema(), &ok(t.kdm_state.snapshot()), ok(ActorId::from_u64(2))));
    let since = t.kdm_state.version();
    // There: a link to Bob, a new field, a deleted view, a moved record, a new task.
    write(&mut other, |tx| model::replace_links(tx, &task, &owner, &[alice.clone(), bob.clone()]));
    write(&mut other, |tx| model::create_field(tx, &people, &field("Age", "number")));
    let view = nth(&t.people.views, 0);
    write(&mut other, |tx| model::delete_view(tx, &people, &view));
    write(&mut other, |tx| model::move_records(tx, &people, std::slice::from_ref(&bob), Some(&alice)));
    let late = nth(&write(&mut other, |tx| model::create_records(tx, &tasks, None, &[object(json!({ title.as_str(): "There" }))], 31, "")), 0);
    write(&mut other, |tx| model::replace_links(tx, &late, &owner, std::slice::from_ref(&bob)));

    ok(t.kdm_state.import_changes(&ok(other.export_changes(&since))));
    let imported = t.kdm_state.take_changed();
    ok(repair::run(&mut t.kdm_state, &imported));
    let mut changed = imported;
    changed.extend(t.kdm_state.take_changed());
    project_changes_into(&t.file, &t.kdm_state, &changed.into(), "import", 12);

    let fresh = new_projected(t.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &t.kdm_state, 13);
    assert_same(&snapshot(&t.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "import");
    let values = record_values(&t.file, "tasks", &task);
    assert_eq!(values.get("owner_name"), Some(&json!(["Ali", "Bob"])));
}

// ---------------------------------------------------------------------------
// Cycles, chains, fan-out, positions, and failures.

/// Sets a field's options without the model's checks, as an outside write of the file can.
fn force_options(kdm_state: &mut KdmState, field: &ObjectId, options: Value) {
    write(kdm_state, |tx| tx.set(field, "options", options).map_err(kition_table_file::TableFileError::from));
}

fn link_field(kdm_state: &mut KdmState, table: &ObjectId, title: &str, target: &ObjectId, single: bool) -> ObjectId {
    let mut options = json!({ "targetTable": target.as_str() });
    if single {
        options["allowMultiple"] = json!(false);
    }
    write(kdm_state, |tx| model::create_field(tx, table, &FieldSpec { options, ..field(title, "linkToRecord") }))
}

fn derived_field(kdm_state: &mut KdmState, table: &ObjectId, title: &str, field_type: &str, options: Value) -> ObjectId {
    write(kdm_state, |tx| model::create_field(tx, table, &FieldSpec { options, ..field(title, field_type) }))
}

fn formula_field(kdm_state: &mut KdmState, table: &ObjectId, title: &str, formula: &str) -> ObjectId {
    write(kdm_state, |tx| model::create_field(tx, table, &FieldSpec { formula: formula.into(), ..field(title, "formula") }))
}

fn named_records(kdm_state: &mut KdmState, table: &ObjectId, name: &ObjectId, names: &[&str]) -> Vec<ObjectId> {
    let rows: Vec<Map<String, Value>> = names.iter().map(|value| object(json!({ name.as_str(): value }))).collect();
    write(kdm_state, |tx| model::create_records(tx, table, None, &rows, 1, ""))
}

/// The longest values text of a live record.
fn largest_values(file: &Projected) -> usize {
    file.index.borrow().live_records().map(|row| row.values.len()).max().unwrap_or(0)
}

/// Projects, checks that values stay small, and that a rebuild into an empty file reads the same.
fn project_bounded(dir: &Path, file: &Projected, kdm_state: &mut KdmState, now: i64, context: &str) {
    project_within(dir, file, kdm_state, now, context, 4_000);
}

/// [`project_bounded`] with a size limit. Values are a function of the document (a rebuild into an
/// empty file reads the same, and a rebuild in place changes nothing), so they cannot grow from
/// one projection to the next.
fn project_within(dir: &Path, file: &Projected, kdm_state: &mut KdmState, now: i64, context: &str, limit: usize) {
    let started = Instant::now();
    project_into(file, kdm_state, "", now);
    assert!(started.elapsed().as_secs() < 5, "{context}: projection took {:?}", started.elapsed());
    assert!(largest_values(file) < limit, "{context}: values grew to {} bytes", largest_values(file));
    let fresh = new_projected(dir, &format!("fresh-{now}.ktable"));
    rebuild_into(&fresh, kdm_state, now);
    assert_same(&snapshot(file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), context);
    let settled = snapshot(file, &Labels::identity(), true);
    rebuild_into(file, kdm_state, now);
    assert_same(&settled, &snapshot(file, &Labels::identity(), true), &format!("{context}: rebuild in place"));
}

/// A table of four records, each linking to the other three.
struct Ring {
    dir: tempfile::TempDir,
    file: Projected,
    kdm_state: KdmState,
    base: ObjectId,
    table: TableIds,
    peers: ObjectId,
    records: Vec<ObjectId>,
}

fn ring() -> Ring {
    let dir = temp();
    let file = new_projected(dir.path(), "ring.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let table = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Nodes", vec![primary("Name")]), None));
    let peers = link_field(&mut kdm_state, &table.table, "Peers", &table.table, false);
    let name = nth(&table.fields, 0);
    let records = named_records(&mut kdm_state, &table.table, &name, &["a", "b", "c", "d"]);
    let edits: Vec<(ObjectId, Vec<ObjectId>)> =
        records.iter().map(|record| (record.clone(), records.iter().filter(|other| *other != record).cloned().collect())).collect();
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &peers, &edits));
    project_into(&file, &mut kdm_state, "", 2);
    Ring { dir, file, kdm_state, base, table, peers, records }
}

#[test]
fn a_self_lookup_stays_bounded() {
    let mut r = ring();
    let name = nth(&r.table.fields, 0);
    let table = r.table.table.clone();
    let lookup = derived_field(&mut r.kdm_state, &table, "Echo", "lookup", json!({ "linkField": r.peers.as_str(), "targetField": name.as_str() }));
    project_into(&r.file, &mut r.kdm_state, "", 3);
    assert_eq!(record_values(&r.file, "nodes", &nth(&r.records, 0)).get("echo"), Some(&json!(["b", "c", "d"])));
    // The lookup now reads itself: a cycle, so it reads its own field as empty.
    force_options(&mut r.kdm_state, &lookup, json!({ "linkField": r.peers.as_str(), "targetField": lookup.as_str() }));
    formula_field(&mut r.kdm_state, &table, "Shown", "concat({name}, {echo})");
    project_bounded(r.dir.path(), &r.file, &mut r.kdm_state, 4, "self lookup");
    let values = record_values(&r.file, "nodes", &nth(&r.records, 0));
    assert_eq!(values.get("echo"), Some(&json!([])));
    assert_eq!(values.get("shown"), Some(&json!("a[]")));
    for (step, value) in ["x", "y", "z"].iter().enumerate() {
        let record = nth(&r.records, step);
        write(&mut r.kdm_state, |tx| model::set_cells(tx, &table, &record, &object(json!({ name.as_str(): value }))));
        project_bounded(r.dir.path(), &r.file, &mut r.kdm_state, 5 + step as i64, "self lookup edit");
    }
}

#[test]
fn whole_record_rollups_of_their_own_table_stay_bounded() {
    let mut r = ring();
    let table = r.table.table.clone();
    let rollup = derived_field(
        &mut r.kdm_state,
        &table,
        "Everything",
        "rollup",
        json!({ "linkField": r.peers.as_str(), "aggregation": "concatenate", "targetField": nth(&r.table.fields, 0).as_str() }),
    );
    force_options(&mut r.kdm_state, &rollup, json!({ "linkField": r.peers.as_str(), "aggregation": "concatenate" }));
    project_bounded(r.dir.path(), &r.file, &mut r.kdm_state, 3, "whole-record rollup");
    let values = record_values(&r.file, "nodes", &nth(&r.records, 0));
    let text = values.get("everything").and_then(Value::as_str).unwrap_or_default().to_owned();
    assert!(text.contains("name:b") && !text.contains("everything:map"), "{text}");
    let _ = &r.base;
}

/// Tables A and B linking to each other, a name each, and two records each, all cross-linked.
struct Pair {
    dir: tempfile::TempDir,
    file: Projected,
    kdm_state: KdmState,
    a: TableIds,
    b: TableIds,
    a_to_b: ObjectId,
    b_to_a: ObjectId,
    a_records: Vec<ObjectId>,
    b_records: Vec<ObjectId>,
}

fn pair() -> Pair {
    let dir = temp();
    let file = new_projected(dir.path(), "pair.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let a = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("A", vec![primary("Name"), field("Num", "number")]), None));
    let b = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("B", vec![primary("Name"), field("Num", "number")]), None));
    let a_to_b = link_field(&mut kdm_state, &a.table, "To B", &b.table, false);
    let b_to_a = link_field(&mut kdm_state, &b.table, "To A", &a.table, false);
    let rows = |prefix: &str, name: &ObjectId, num: &ObjectId| -> Vec<Map<String, Value>> {
        (1..=2).map(|index| object(json!({ name.as_str(): format!("{prefix}{index}"), num.as_str(): index }))).collect()
    };
    let a_rows = rows("a", &nth(&a.fields, 0), &nth(&a.fields, 1));
    let b_rows = rows("b", &nth(&b.fields, 0), &nth(&b.fields, 1));
    let a_records = write(&mut kdm_state, |tx| model::create_records(tx, &a.table, None, &a_rows, 1, ""));
    let b_records = write(&mut kdm_state, |tx| model::create_records(tx, &b.table, None, &b_rows, 1, ""));
    let to_b: Vec<(ObjectId, Vec<ObjectId>)> = a_records.iter().map(|record| (record.clone(), b_records.clone())).collect();
    let to_a: Vec<(ObjectId, Vec<ObjectId>)> = b_records.iter().map(|record| (record.clone(), a_records.clone())).collect();
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &a_to_b, &to_b));
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &b_to_a, &to_a));
    project_into(&file, &mut kdm_state, "", 2);
    Pair { dir, file, kdm_state, a, b, a_to_b, b_to_a, a_records, b_records }
}

#[test]
fn mutual_lookups_across_tables_stay_bounded() {
    let mut p = pair();
    let (a, b) = (p.a.table.clone(), p.b.table.clone());
    let l1 = derived_field(
        &mut p.kdm_state,
        &a,
        "From B",
        "lookup",
        json!({ "linkField": p.a_to_b.as_str(), "targetField": nth(&p.b.fields, 0).as_str() }),
    );
    let l2 = derived_field(&mut p.kdm_state, &b, "From A", "lookup", json!({ "linkField": p.b_to_a.as_str(), "targetField": l1.as_str() }));
    project_into(&p.file, &mut p.kdm_state, "", 3);
    assert_eq!(record_values(&p.file, "b", &nth(&p.b_records, 0)).get("from_a"), Some(&json!([["b1", "b2"], ["b1", "b2"]])));
    force_options(&mut p.kdm_state, &l1, json!({ "linkField": p.a_to_b.as_str(), "targetField": l2.as_str() }));
    project_bounded(p.dir.path(), &p.file, &mut p.kdm_state, 4, "mutual lookups");
    let values = record_values(&p.file, "a", &nth(&p.a_records, 0));
    assert_eq!(values.get("from_b"), Some(&json!([])));
    let num = nth(&p.a.fields, 1);
    let record = nth(&p.a_records, 1);
    write(&mut p.kdm_state, |tx| model::set_cells(tx, &a, &record, &object(json!({ num.as_str(): 9 }))));
    project_bounded(p.dir.path(), &p.file, &mut p.kdm_state, 5, "mutual lookups edit");
}

#[test]
fn mutual_rollups_stay_bounded() {
    let mut p = pair();
    let (a, b) = (p.a.table.clone(), p.b.table.clone());
    let r1 = derived_field(
        &mut p.kdm_state,
        &a,
        "B sum",
        "rollup",
        json!({ "linkField": p.a_to_b.as_str(), "targetField": nth(&p.b.fields, 1).as_str(), "aggregation": "sum" }),
    );
    let r2 = derived_field(
        &mut p.kdm_state,
        &b,
        "A sum",
        "rollup",
        json!({ "linkField": p.b_to_a.as_str(), "targetField": r1.as_str(), "aggregation": "sum" }),
    );
    project_into(&p.file, &mut p.kdm_state, "", 3);
    // b's A sum: two a records each with B sum 1 + 2.
    assert_eq!(record_values(&p.file, "b", &nth(&p.b_records, 0)).get("a_sum"), Some(&json!(6)));
    force_options(&mut p.kdm_state, &r1, json!({ "linkField": p.a_to_b.as_str(), "targetField": r2.as_str(), "aggregation": "sum" }));
    project_bounded(p.dir.path(), &p.file, &mut p.kdm_state, 4, "mutual rollups");
    let values = record_values(&p.file, "a", &nth(&p.a_records, 0));
    assert_eq!(values.get("b_sum"), Some(&json!(0)));
}

/// A running total over a chain of `n` records (`cum = num + prev_cum`, `prev_cum` the previous
/// record's `cum`) and a summary record summing every `cum`. Checks incremental, rebuilt, and
/// edited values against the arithmetic.
fn running_total(n: i64, reverse: bool) {
    let dir = temp();
    let file = new_projected(dir.path(), "chain.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let chain = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Chain", vec![primary("Name"), field("Num", "number")]), None));
    let table = chain.table.clone();
    let (name, num) = (nth(&chain.fields, 0), nth(&chain.fields, 1));
    let prev = link_field(&mut kdm_state, &table, "Prev", &table, true);
    let prev_cum = derived_field(&mut kdm_state, &table, "Prev cum", "rollup", json!({ "aggregation": "sum" }));
    let cum = formula_field(&mut kdm_state, &table, "Cum", "{num} + {prev_cum}");
    // Circular per field (refused by the model), not per record.
    force_options(&mut kdm_state, &prev_cum, json!({ "linkField": prev.as_str(), "targetField": cum.as_str(), "aggregation": "sum" }));
    let summary = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Summary", vec![primary("Name")]), None));
    let all = link_field(&mut kdm_state, &summary.table, "All", &table, false);
    derived_field(
        &mut kdm_state,
        &summary.table,
        "Total",
        "rollup",
        json!({ "linkField": all.as_str(), "targetField": cum.as_str(), "aggregation": "sum" }),
    );
    let mut rows: Vec<Map<String, Value>> = (1..=n).map(|index| object(json!({ name.as_str(): format!("c{index}"), num.as_str(): index }))).collect();
    if reverse {
        rows.reverse();
    }
    let mut records = write(&mut kdm_state, |tx| model::create_records(tx, &table, None, &rows, 1, ""));
    if reverse {
        records.reverse();
    }
    let mut edits: Vec<(ObjectId, Vec<ObjectId>)> = records.windows(2).map(|pair| (nth(pair, 1), vec![nth(pair, 0)])).collect();
    if reverse {
        edits.reverse();
    }
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &prev, &edits));
    let total_row = nth(&named_records(&mut kdm_state, &summary.table, &nth(&summary.fields, 0), &["total"]), 0);
    write(&mut kdm_state, |tx| model::replace_links(tx, &total_row, &all, &records));
    project_into(&file, &mut kdm_state, "", 2);

    let expected_total = |offset: i64| n * (n + 1) * (n + 2) / 6 + offset * n;
    let total = |file: &Projected| record_values(file, "summary", &total_row).get("total").cloned();
    assert_eq!(total(&file), Some(json!(expected_total(0))), "incremental, n = {n}");
    let last = nth(&records, usize::try_from(n - 1).unwrap_or(0));
    assert_eq!(record_values(&file, "chain", &last).get("cum"), Some(&json!(n * (n + 1) / 2)));
    let fresh = new_projected(dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &kdm_state, 3);
    assert_eq!(total(&fresh), Some(json!(expected_total(0))), "rebuild, n = {n}");

    // The first number changes: every cum moves, once each.
    let first = nth(&records, 0);
    write(&mut kdm_state, |tx| model::set_cells(tx, &table, &first, &object(json!({ num.as_str(): 10 }))));
    project_into(&file, &mut kdm_state, "", 4);
    assert_eq!(total(&file), Some(json!(expected_total(9))), "edited, n = {n}");
    let recomputed = file.recomputed.get();
    assert!(recomputed <= (n + 1) as u64, "{recomputed} recomputes for n = {n}");
}

#[test]
fn a_running_total_of_thirty_records_is_exact() {
    running_total(30, false);
    running_total(30, true);
}

#[test]
fn a_running_total_of_two_hundred_records_is_exact() {
    running_total(200, false);
    running_total(200, true);
}

#[test]
fn editing_a_field_nobody_reads_recomputes_only_its_record() {
    let dir = temp();
    let file = new_projected(dir.path(), "fan.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let target =
        write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Target", vec![primary("Title"), field("Note", "text")]), None));
    let refs = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Refs", vec![primary("Name")]), None));
    let link = link_field(&mut kdm_state, &refs.table, "Target", &target.table, false);
    let title = nth(&target.fields, 0);
    let note = nth(&target.fields, 1);
    derived_field(&mut kdm_state, &refs.table, "Target title", "lookup", json!({ "linkField": link.as_str(), "targetField": title.as_str() }));
    let x = nth(&named_records(&mut kdm_state, &target.table, &title, &["x"]), 0);
    let rows: Vec<Map<String, Value>> = (0..10_000).map(|index| object(json!({ nth(&refs.fields, 0).as_str(): format!("r{index}") }))).collect();
    let sources = write(&mut kdm_state, |tx| model::create_records(tx, &refs.table, None, &rows, 1, ""));
    let edits: Vec<(ObjectId, Vec<ObjectId>)> = sources.iter().map(|source| (source.clone(), vec![x.clone()])).collect();
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &link, &edits));
    project_into(&file, &mut kdm_state, "", 2);

    let table = target.table.clone();
    write(&mut kdm_state, |tx| model::set_cells(tx, &table, &x, &object(json!({ note.as_str(): "n" }))));
    project_into(&file, &mut kdm_state, "", 3);
    assert_eq!(file.recomputed.get(), 1);
    // The primary field is read by every chip and lookup.
    write(&mut kdm_state, |tx| model::set_cells(tx, &table, &x, &object(json!({ title.as_str(): "y" }))));
    project_into(&file, &mut kdm_state, "", 4);
    assert_eq!(file.recomputed.get(), 10_001);
    assert_eq!(record_values(&file, "refs", &nth(&sources, 77)).get("target_title"), Some(&json!(["y"])));
}

#[test]
fn schema_changes_recompute_only_tables_that_need_it() {
    let mut t = linked();
    let people = t.people.table.clone();
    // A stored field nobody names: no record changes.
    let age = write(&mut t.kdm_state, |tx| model::create_field(tx, &people, &field("Age", "number")));
    project_into(&t.file, &mut t.kdm_state, "", 11);
    assert_eq!(t.file.recomputed.get(), 0);
    // Moving fields of a table without formulas changes no value either.
    write(&mut t.kdm_state, |tx| model::move_fields(tx, &people, std::slice::from_ref(&age), 0));
    project_into(&t.file, &mut t.kdm_state, "", 12);
    assert_eq!(t.file.recomputed.get(), 0);
    // A formula naming a new field recomputes its table's records.
    formula_field(&mut t.kdm_state, &people, "Older", "{years} + 1");
    project_into(&t.file, &mut t.kdm_state, "", 13);
    assert_eq!(t.file.recomputed.get(), 2);
    write(&mut t.kdm_state, |tx| model::create_field(tx, &people, &field("Years", "number")));
    project_into(&t.file, &mut t.kdm_state, "", 14);
    assert_eq!(t.file.recomputed.get(), 2);
}

#[test]
fn formulas_settle_through_long_forward_chains() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    // f1 reads f2 ... f5 reads the title: each placed before the one it reads.
    for (index, formula) in ["concat({f5}, '!')", "concat({f4}, '!')", "concat({f3}, '!')", "concat({f2}, '!')"].iter().enumerate() {
        let title = format!("F{}", 4 - index);
        write(&mut t.kdm_state, |tx| {
            model::create_field(tx, &tasks, &FieldSpec { formula: (*formula).into(), order: Some(1), ..field(&title, "formula") })
        });
    }
    formula_field(&mut t.kdm_state, &tasks, "F5", "upper({title})");
    project_into(&t.file, &mut t.kdm_state, "", 11);
    let values = record_values(&t.file, "tasks", &t.task);
    assert_eq!(values.get("f1"), Some(&json!("WRITE!!!!")));
    assert_eq!(values.get("f2"), Some(&json!("WRITE!!!")));
    let fresh = new_projected(t.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &t.kdm_state, 12);
    assert_same(&snapshot(&t.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "forward chain");
}

#[test]
fn an_unrepaired_kdm_state_with_duplicate_names_is_refused() {
    let mut t = linked();
    let tasks = t.tasks.table.clone();
    let notes = write(&mut t.kdm_state, |tx| model::create_field(tx, &tasks, &field("Notes", "text")));
    project_into(&t.file, &mut t.kdm_state, "", 11);
    write(&mut t.kdm_state, |tx| tx.set(&notes, "name", json!("title")).map_err(kition_table_file::TableFileError::from));
    let changed = t.kdm_state.take_changes();
    let before = index::dump(&t.file.index.borrow());
    let failed = t.file.index.borrow_mut().apply_with_history(&t.kdm_state, &changed);
    match failed {
        Err(kition_table_file::TableFileError::Invalid(message)) => {
            assert!(message.starts_with("unrepaired KDM state: duplicate field name"), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(index::dump(&t.file.index.borrow()), before, "a refused write applies nothing");

    let people = t.people.table.clone();
    write(&mut t.kdm_state, |tx| tx.set(&people, "name", json!("tasks")).map_err(kition_table_file::TableFileError::from));
    let failed = t.file.index.borrow_mut().apply_all(&t.kdm_state);
    assert!(
        matches!(&failed, Err(kition_table_file::TableFileError::Invalid(message)) if message.starts_with("unrepaired KDM state: duplicate")),
        "{failed:?}"
    );
    let built = Index::build(&t.kdm_state);
    assert!(
        matches!(&built, Err(kition_table_file::TableFileError::Invalid(message)) if message.starts_with("unrepaired KDM state: duplicate")),
        "{:?}",
        built.err()
    );
}

fn positions(file: &impl Reads, table: &str) -> Vec<(String, i64)> {
    ok(file.list_records(table_id(file, table)))
        .into_iter()
        .map(|record| (record.values.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(), record.order))
        .collect()
}

#[test]
fn positions_keep_gaps_and_rewrite_few_rows() {
    let mut r = ring();
    let table = r.table.table.clone();
    let name = nth(&r.table.fields, 0);
    let pairs = |list: &[(&str, i64)]| -> Vec<(String, i64)> { list.iter().map(|(name, position)| ((*name).to_owned(), *position)).collect() };
    assert_eq!(positions(&r.file, "nodes"), pairs(&[("a", 1), ("b", 2), ("c", 3), ("d", 4)]));
    // A delete renumbers nothing.
    let a = nth(&r.records, 0);
    write(&mut r.kdm_state, |tx| model::delete_records(tx, &table, &[a]));
    let change = project_into(&r.file, &mut r.kdm_state, "", 3);
    assert!(change.records_reordered.is_empty());
    assert_eq!(positions(&r.file, "nodes"), pairs(&[("b", 2), ("c", 3), ("d", 4)]));
    // A move to the end rewrites the moved row.
    let b = nth(&r.records, 1);
    write(&mut r.kdm_state, |tx| model::move_records(tx, &table, std::slice::from_ref(&b), None));
    let change = project_into(&r.file, &mut r.kdm_state, "", 4);
    assert_eq!(change.records_reordered, vec![table_id(&r.file, "nodes")]);
    assert_eq!(positions(&r.file, "nodes"), pairs(&[("c", 3), ("d", 4), ("b", 5)]));
    // An insert at the top takes the free position there.
    let c = nth(&r.records, 2);
    let rows = [object(json!({ name.as_str(): "e" }))];
    write(&mut r.kdm_state, |tx| model::create_records(tx, &table, Some(&model::Anchor::Before(c.clone())), &rows, 5, ""));
    project_into(&r.file, &mut r.kdm_state, "", 5);
    assert_eq!(positions(&r.file, "nodes"), pairs(&[("e", 1), ("c", 3), ("d", 4), ("b", 5)]));
    // Two more at the top: the first takes 2, then the block from 1 moves forward.
    let e = some(ok(r.file.list_records(table_id(&r.file, "nodes"))).into_iter().next().map(|record| ObjectId::from_string(record.row_key)), "e");
    let rows = [object(json!({ name.as_str(): "f" })), object(json!({ name.as_str(): "g" }))];
    write(&mut r.kdm_state, |tx| model::create_records(tx, &table, Some(&model::Anchor::Before(e.clone())), &rows, 6, ""));
    project_into(&r.file, &mut r.kdm_state, "", 6);
    let order: Vec<String> = positions(&r.file, "nodes").into_iter().map(|(name, _)| name).collect();
    assert_eq!(order, vec!["f", "g", "e", "c", "d", "b"]);
    let fresh = new_projected(r.dir.path(), "fresh.ktable");
    rebuild_into(&fresh, &r.kdm_state, 7);
    assert_same(&snapshot(&r.file, &Labels::identity(), false), &snapshot(&fresh, &Labels::identity(), false), "positions");
}

/// Random derived fields wired without the model's cycle check (self and mutual lookups,
/// rollups, formulas, chains), random cells, links, and records: every projection stays bounded
/// and reads like a rebuild into an empty file.
fn run_cycles(seed: u64, steps: usize) {
    let mut rng = Rng::new(seed);
    let mut p = pair();
    let (a, b) = (p.a.table.clone(), p.b.table.clone());
    let a_self = link_field(&mut p.kdm_state, &a, "Self", &a, false);
    project_into(&p.file, &mut p.kdm_state, "", 3);
    let tables = [a.clone(), b.clone()];
    let mut now = 10;
    for step in 0..steps {
        let table_index = rng.below(2);
        let table = nth(&tables, table_index);
        let other = nth(&tables, 1 - table_index);
        let view = ModelView::new(&p.kdm_state);
        let fields = ok(view.fields(&table));
        let other_fields = ok(view.fields(&other));
        let records = ok(view.record_ids(&table));
        let other_records = ok(view.record_ids(&other));
        let links: Vec<(ObjectId, ObjectId)> =
            if table == a { vec![(a_self.clone(), a.clone()), (p.a_to_b.clone(), b.clone())] } else { vec![(p.b_to_a.clone(), a.clone())] };
        let pick_field =
            |rng: &mut Rng, fields: &[kition_table_file::kdm::read::FieldData]| fields.get(rng.below(fields.len())).map(|field| field.id.clone());
        match rng.below(10) {
            0..=2 if fields.len() < 12 => {
                let (link, target_table) = nth(&links, rng.below(links.len()));
                let targets = if target_table == table {
                    fields.clone()
                } else if target_table == other {
                    other_fields.clone()
                } else {
                    Vec::new()
                };
                let kind = rng.below(3);
                let title = format!("D{step}");
                let id = match kind {
                    0 | 1 => {
                        derived_field(&mut p.kdm_state, &table, &title, if kind == 0 { "lookup" } else { "rollup" }, json!({ "aggregation": "sum" }))
                    }
                    _ => formula_field(&mut p.kdm_state, &table, &title, "1"),
                };
                let options = match kind {
                    0 => {
                        json!({ "linkField": link.as_str(), "targetField": pick_field(&mut rng, &targets).map(|f| f.to_string()) })
                    }
                    1 => {
                        let aggregation = ["sum", "count", "concat", "max"][rng.below(4)];
                        match pick_field(&mut rng, &targets).filter(|_| rng.below(4) != 0) {
                            Some(target) => {
                                json!({ "linkField": link.as_str(), "targetField": target.as_str(), "aggregation": aggregation })
                            }
                            None => {
                                json!({ "linkField": link.as_str(), "aggregation": aggregation })
                            }
                        }
                    }
                    _ => Value::Null,
                };
                if kind == 2 {
                    let names: Vec<String> = fields.iter().map(|field| field.name.clone()).chain([format!("d{step}")]).collect();
                    let first = nth(&names, rng.below(names.len()));
                    let second = nth(&names, rng.below(names.len()));
                    let formula = format!("concat({{{first}}}, '+', {{{second}}})");
                    write(&mut p.kdm_state, |tx| tx.set(&id, "formula", json!(formula)).map_err(kition_table_file::TableFileError::from));
                } else {
                    force_options(&mut p.kdm_state, &id, options);
                }
            }
            3 if !records.is_empty() => {
                let record = nth(&records, rng.below(records.len()));
                let cell = nth(&fields, rng.below(2.min(fields.len())));
                let value = if cell.field_type == "number" { json!(rng.below(9)) } else { json!(format!("v{}", rng.below(5))) };
                write(&mut p.kdm_state, |tx| model::set_cells(tx, &table, &record, &object(json!({ cell.id.as_str(): value }))));
            }
            4..=6 if !records.is_empty() => {
                let (link, target_table) = nth(&links, rng.below(links.len()));
                let pool = if target_table == table { &records } else { &other_records };
                let record = nth(&records, rng.below(records.len()));
                let targets: Vec<ObjectId> = pool.iter().filter(|_| rng.below(2) == 0).cloned().collect();
                write(&mut p.kdm_state, |tx| model::replace_links(tx, &record, &link, &targets));
            }
            7 if records.len() < 8 => {
                let name = nth(&fields, 0);
                let rows = [object(json!({ name.id.as_str(): format!("n{step}") }))];
                write(&mut p.kdm_state, |tx| model::create_records(tx, &table, None, &rows, now, ""));
            }
            8 if records.len() > 1 => {
                let record = nth(&records, rng.below(records.len()));
                write(&mut p.kdm_state, |tx| model::delete_records(tx, &table, &[record]).map(|_| ()));
            }
            _ => {
                let derived: Vec<&kition_table_file::kdm::read::FieldData> =
                    fields.iter().filter(|field| field.field_type == "lookup" || field.field_type == "rollup").collect();
                if let Some(field) = derived.get(rng.below(derived.len().max(1))) {
                    let (link, target_table) = nth(&links, rng.below(links.len()));
                    let targets = if target_table == table { &fields } else { &other_fields };
                    let target = pick_field(&mut rng, targets);
                    force_options(
                        &mut p.kdm_state,
                        &field.id,
                        json!({ "linkField": link.as_str(), "targetField": target.map(|f| f.to_string()), "aggregation": "concatenate" }),
                    );
                }
            }
        }
        now += 1;
        // Whole-record rollups of whole-record rollups nest once per field: the ceiling is the
        // structure's; the rebuild checks show values do not grow between projections.
        project_within(p.dir.path(), &p.file, &mut p.kdm_state, now, &format!("cycles seed {seed} step {step}"), 1 << 20);
    }
}

#[test]
fn random_cycles_and_chains_stay_bounded_and_match_rebuilds() {
    for seed in 1..=4 {
        run_cycles(seed, 40);
    }
}

// ---------------------------------------------------------------------------
// Timings.

/// Applies what changed to the index and answers how long it took.
fn timed_projection(file: &Projected, kdm_state: &mut KdmState, now: i64) -> std::time::Duration {
    let changed = kdm_state.take_changes();
    let started = Instant::now();
    let (_, events) = ok(file.index.borrow_mut().apply_with_history(kdm_state, &changed));
    let elapsed = started.elapsed();
    file.session.borrow_mut().log(events, "", now);
    *file.applied.borrow_mut() = true;
    elapsed
}

#[test]
#[ignore = "timing; run with --release -- --ignored --nocapture"]
fn projection_timings() {
    let dir = temp();
    let file = new_projected(dir.path(), "big.ktable");
    let mut kdm_state = new_kdm_state(1);
    let base = base_in(&mut kdm_state);
    let ids = write(&mut kdm_state, |tx| {
        model::create_table(tx, &base, &table_spec("Big", vec![primary("Title"), field("Count", "number"), field("Notes", "text")]), None)
    });
    let title = nth(&ids.fields, 0);
    let count = nth(&ids.fields, 1);
    write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &FieldSpec { formula: "{count} * 2".into(), ..field("Double", "formula") }));
    let rows: Vec<Map<String, Value>> =
        (0..10_000).map(|index| object(json!({ title.as_str(): format!("r{index}"), count.as_str(): index }))).collect();
    let records = write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, None, &rows, 1, ""));
    kdm_state.take_changed();

    let started = Instant::now();
    let mut built = ok(Index::build(&kdm_state));
    let rebuild = started.elapsed();
    built.set_document_id(file.document_id.clone());
    *file.index.borrow_mut() = built;
    *file.applied.borrow_mut() = true;

    let edits: Vec<(ObjectId, Map<String, Value>)> =
        records.iter().take(1_000).map(|record| (record.clone(), object(json!({ count.as_str(): -1 })))).collect();
    write(&mut kdm_state, |tx| model::set_cells_many(tx, &ids.table, &edits));
    let many = timed_projection(&file, &mut kdm_state, 3);

    let record = nth(&records, 5_000);
    let table = ids.table.clone();
    write(&mut kdm_state, |tx| model::set_cells(tx, &table, &record, &object(json!({ count.as_str(): 7 }))));
    let one = timed_projection(&file, &mut kdm_state, 4);

    write(&mut kdm_state, |tx| model::create_records(tx, &table, None, &[object(json!({ title.as_str(): "new" }))], 5, ""));
    let create = timed_projection(&file, &mut kdm_state, 5);

    // A second table of 1,000 records linking to the first, with a lookup of the title.
    let refs = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Refs", vec![primary("Name")]), None));
    let target = ids.table.clone();
    let link = write(&mut kdm_state, |tx| {
        model::create_field(tx, &refs.table, &FieldSpec { options: json!({ "targetTable": target.as_str() }), ..field("Big", "linkToRecord") })
    });
    write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &refs.table,
            &FieldSpec { options: json!({ "linkField": link.as_str(), "targetField": title.as_str() }), ..field("Big title", "lookup") },
        )
    });
    let name = nth(&refs.fields, 0);
    let rows: Vec<Map<String, Value>> = (0..1_000).map(|index| object(json!({ name.as_str(): format!("ref{index}") }))).collect();
    let sources = write(&mut kdm_state, |tx| model::create_records(tx, &refs.table, None, &rows, 6, ""));
    timed_projection(&file, &mut kdm_state, 6);
    let edits: Vec<(ObjectId, Vec<ObjectId>)> =
        sources.iter().enumerate().map(|(index, source)| (source.clone(), vec![nth(&records, index % 10)])).collect();
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &link, &edits));
    let links = timed_projection(&file, &mut kdm_state, 7);

    // One title edit refreshes the lookups of the 100 records linking to it.
    let linked = nth(&records, 3);
    write(&mut kdm_state, |tx| model::set_cells(tx, &table, &linked, &object(json!({ title.as_str(): "renamed" }))));
    let fan_out = timed_projection(&file, &mut kdm_state, 8);

    let started = Instant::now();
    ok(Index::build(&kdm_state));
    let rebuild_links = started.elapsed();

    println!(
        "index of 10k records: {rebuild:?}; 1,000-cell set_cells_many: {many:?}; one cell: {one:?}; \
         one new record: {create:?}; 1,000 link replacements: {links:?}; one cell under 100 lookups: {fan_out:?}; \
         index of 11k records and 1,000 links: {rebuild_links:?}"
    );
    // Positions on 100,000 records: a delete at the top, a move from top to bottom, an insert at
    // the top.
    let huge = write(&mut kdm_state, |tx| model::create_table(tx, &base, &table_spec("Huge", vec![primary("Title")]), None));
    let huge_title = nth(&huge.fields, 0);
    let rows: Vec<Map<String, Value>> = (0..100_000).map(|index| object(json!({ huge_title.as_str(): format!("h{index}") }))).collect();
    let huge_records = write(&mut kdm_state, |tx| model::create_records(tx, &huge.table, None, &rows, 10, ""));
    timed_projection(&file, &mut kdm_state, 10);
    let huge_table = huge.table.clone();
    let top = nth(&huge_records, 0);
    write(&mut kdm_state, |tx| model::delete_records(tx, &huge_table, &[top]).map(|_| ()));
    let delete_top = timed_projection(&file, &mut kdm_state, 11);
    let second = nth(&huge_records, 1);
    write(&mut kdm_state, |tx| model::move_records(tx, &huge_table, std::slice::from_ref(&second), None));
    let move_down = timed_projection(&file, &mut kdm_state, 12);
    let third = nth(&huge_records, 2);
    write(&mut kdm_state, |tx| {
        model::create_records(tx, &huge_table, Some(&model::Anchor::Before(third.clone())), &[object(json!({ huge_title.as_str(): "top" }))], 13, "")
    });
    let insert_top = timed_projection(&file, &mut kdm_state, 13);
    write(&mut kdm_state, |tx| {
        model::create_records(
            tx,
            &huge_table,
            Some(&model::Anchor::Before(third.clone())),
            &[object(json!({ huge_title.as_str(): "top 2" }))],
            14,
            "",
        )
    });
    let insert_dense = timed_projection(&file, &mut kdm_state, 14);
    println!(
        "100k records: delete at the top {delete_top:?}; move top to bottom {move_down:?}; \
         insert at the top (into the gap) {insert_top:?}; insert at the top (no gap, shifts the block) {insert_dense:?}"
    );

    let source =
        some(ok(file.list_records(table_id(&file, "refs"))).into_iter().find(|record| record.row_key == nth(&sources, 3).as_str()), "source");
    assert_eq!(source.values.get("big_title"), Some(&json!(["renamed"])));
    let values = record_values(&file, "big", &record);
    assert_eq!(values.get("double"), Some(&json!(14)));
}
