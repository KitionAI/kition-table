//! Derived values in dependency order.
//!
//! A projection seeds the records whose values may have changed, each with the field names that
//! may have changed. Discovery follows the links back to the records that read those names (a
//! lookup or rollup of a changed field, a whole-record rollup, or a chip showing a changed
//! primary field), with the names their readers derive. The reached records form a graph
//! (dependency to dependent); its strongly connected components are processed dependencies first
//! (Tarjan), each record once, and only when a record it reads actually changed a name it reads.
//!
//! A component with more than one record (or a record linking to itself) is iterated to a
//! fixpoint. The `(record, field)` pairs that depend on themselves form cycles, found over the
//! whole document (so incremental projections and rebuilds agree) among the fields on a cycle of
//! the field dependency graph: each field of a cycle reads the other fields of its cycle as
//! missing, so its value depends only on values outside the cycle, the iteration converges, and
//! nothing nests without bound. A running total is circular per field but not per record, and
//! computes exactly.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::rc::Rc;

use kition_kdm::ObjectId;
use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value};

use super::{Projector, TableSchema};
use crate::computed::{DeriveSource, Deriver, LinkTarget, formula_references};
use crate::source::Field;
use crate::{Result, file, json};

/// The `(record, field)` cycles last projected, so a change of membership is noticed.
const CYCLES_KEY: &str = "kdm_projected_cycles";

/// The `(record, field)` pairs on a cycle: by record, the field names with their cycle id.
pub(crate) type Cycles = HashMap<i64, HashMap<String, usize>>;

/// What derivation reads and writes besides the values it derives from ([`DeriveSource`]): the
/// live tables, fields, records and links, by integer id. The relational projection
/// ([`Projector`]) and the in-memory [`crate::index::Index`] both answer it, so both derive the
/// same values the same way.
pub(crate) trait DeriveHost: DeriveSource {
    /// Every live table with its primary field id as stored (which may name no live field of
    /// the table).
    fn live_tables(&self) -> Result<Vec<(i64, Option<i64>)>>;

    /// A live table's fields, as derivation reads them.
    fn derive_schema(&mut self, table: i64) -> Result<Rc<TableSchema>>;

    /// A live table's live records.
    fn table_records(&self, table: i64) -> Result<Vec<i64>>;

    /// A live record's table and row key.
    fn record_row(&self, id: i64) -> Result<Option<(i64, String)>>;

    /// `(from record, link field)` of every link to the record `record` of `table`.
    fn linkers(&self, table: i64, record: i64) -> Result<Vec<(i64, i64)>>;

    /// `(from record, to record)` of every link of the link field `field`.
    fn field_links(&self, field: i64) -> Result<Vec<(i64, i64)>>;

    /// Starts recomputing a record: its values now, `None` when it is not live.
    fn begin_compute(&mut self, id: i64) -> Result<Option<String>>;

    /// The record's stored cells by field name, which its derived values are computed from.
    fn record_stored_values(&self, schema: &TableSchema, key: &str) -> Result<Map<String, Value>>;

    /// Writes a record's recomputed `values` (its values were `current`); answers the names whose
    /// values changed.
    fn store_derived(&mut self, id: i64, table: i64, key: &str, current: String, values: Map<String, Value>) -> Result<HashSet<String>>;
}

/// What may have changed in a record, seeding its recomputation.
#[derive(Debug, Clone)]
pub(crate) enum Seed {
    /// Anything: a new record, a schema change, a rebuild.
    All,
    /// These names (stored cells that changed).
    Names(HashSet<String>),
    /// The derived fields reading through this link field (its links changed).
    Link(i64),
}

#[derive(Debug, Clone, Default)]
struct NameSet {
    all: bool,
    names: HashSet<String>,
}

impl NameSet {
    fn contains(&self, name: &str) -> bool {
        self.all || self.names.contains(name)
    }

    fn is_empty(&self) -> bool {
        !self.all && self.names.is_empty()
    }

    /// Adds `other`; answers whether anything was new.
    fn merge(&mut self, other: NameSet) -> bool {
        if self.all {
            return false;
        }
        if other.all {
            self.all = true;
            return true;
        }
        let before = self.names.len();
        self.names.extend(other.names);
        self.names.len() != before
    }
}

/// What a derived field reads of the records its link field links to.
#[derive(Debug, Clone)]
enum Reads {
    Name(String),
    /// Every field: a rollup without a target field.
    Whole,
}

impl Reads {
    fn matches(&self, names: &NameSet) -> bool {
        match self {
            Reads::Name(name) => names.contains(name),
            Reads::Whole => !names.is_empty(),
        }
    }

    fn matches_set(&self, names: &HashSet<String>) -> bool {
        match self {
            Reads::Name(name) => names.contains(name),
            Reads::Whole => !names.is_empty(),
        }
    }
}

/// A derived field reading through a link field of its own table.
#[derive(Debug, Clone)]
struct Reader {
    name: String,
    reads: Reads,
}

#[derive(Debug, Clone, Default)]
struct TableInfo {
    derived: HashSet<String>,
    /// Formulas of the table naming each field name.
    formula_readers: HashMap<String, Vec<String>>,
    primary: Option<String>,
}

/// The document's derived-field dependencies, from the live field rows.
#[derive(Debug, Clone, Default)]
pub(crate) struct Graph {
    tables: HashMap<i64, TableInfo>,
    /// Readers by link field id.
    readers: HashMap<i64, Vec<Reader>>,
    field_names: HashMap<i64, String>,
    /// Every live field by id.
    fields: HashMap<i64, Field>,
    /// The field dependency graph: by derived field id, the fields its value reads.
    depends_on: BTreeMap<i64, Vec<i64>>,
    /// The derived fields on a cycle of the field dependency graph, one list per strongly
    /// connected component. Only such fields can be on a `(record, field)` cycle.
    field_cycles: Vec<Vec<i64>>,
    /// Tables holding a field of `field_cycles`.
    cyclic_tables: HashSet<i64>,
}

impl Graph {
    fn info(&self, table: i64) -> Option<&TableInfo> {
        self.tables.get(&table)
    }

    /// Whether a field is on a cycle of the field dependency graph.
    pub(crate) fn has_cycles(&self) -> bool {
        !self.cyclic_tables.is_empty()
    }

    /// `names` with every formula of `table` that reads them, transitively.
    fn closure(&self, table: i64, names: NameSet) -> NameSet {
        if names.all {
            return names;
        }
        let Some(info) = self.info(table) else {
            return names;
        };
        let mut out = names.names.clone();
        let mut queue: Vec<String> = names.names.into_iter().collect();
        while let Some(name) = queue.pop() {
            for reader in info.formula_readers.get(&name).into_iter().flatten() {
                if out.insert(reader.clone()) {
                    queue.push(reader.clone());
                }
            }
        }
        NameSet { all: false, names: out }
    }

    fn seed_names(&self, table: i64, seed: &Seed) -> NameSet {
        match seed {
            Seed::All => NameSet { all: true, names: HashSet::new() },
            Seed::Names(names) => self.closure(table, NameSet { all: false, names: names.clone() }),
            Seed::Link(link) => self.closure(
                table,
                NameSet { all: false, names: self.readers.get(link).into_iter().flatten().map(|reader| reader.name.clone()).collect() },
            ),
        }
    }

    /// The graph as text, one sorted line per fact: for comparing two sources' graphs in tests.
    pub(crate) fn dump(&self, out: &mut String) {
        let mut tables: Vec<&i64> = self.tables.keys().collect();
        tables.sort_unstable();
        for table in tables {
            let Some(info) = self.tables.get(table) else { continue };
            let mut derived: Vec<&String> = info.derived.iter().collect();
            derived.sort_unstable();
            let mut readers: Vec<(String, Vec<String>)> = info
                .formula_readers
                .iter()
                .map(|(name, formulas)| {
                    let mut formulas = formulas.clone();
                    formulas.sort_unstable();
                    (name.clone(), formulas)
                })
                .collect();
            readers.sort_unstable();
            let _ = writeln!(out, "deps table {table} primary={:?} derived={derived:?} formula_readers={readers:?}", info.primary);
        }
        let mut links: Vec<&i64> = self.readers.keys().collect();
        links.sort_unstable();
        for link in links {
            let mut readers: Vec<String> = self
                .readers
                .get(link)
                .into_iter()
                .flatten()
                .map(|reader| match &reader.reads {
                    Reads::Name(name) => format!("{} reads {name}", reader.name),
                    Reads::Whole => format!("{} reads *", reader.name),
                })
                .collect();
            readers.sort_unstable();
            let _ = writeln!(out, "deps link {link} readers={readers:?}");
        }
        for (field, reads) in &self.depends_on {
            let mut reads = reads.clone();
            reads.sort_unstable();
            let _ = writeln!(out, "deps field {field} reads={reads:?}");
        }
        let mut cycles: Vec<Vec<i64>> = self
            .field_cycles
            .iter()
            .map(|members| {
                let mut members = members.clone();
                members.sort_unstable();
                members
            })
            .collect();
        cycles.sort_unstable();
        for members in cycles {
            let _ = writeln!(out, "deps cycle {members:?}");
        }
    }
}

/// One record reached by discovery.
struct Node {
    table: i64,
    key: String,
    names: NameSet,
    /// `(dependent record, link field)`: the dependent links to this record through the field.
    out: Vec<(i64, i64)>,
}

impl Projector<'_> {
    /// Recomputes the derived values of every seeded record and of the records that read them.
    pub(super) fn derive(&mut self) -> Result<()> {
        self.recomputed = 0;
        let mut seeds = std::mem::take(&mut self.seeds);
        for table in self.recompute_tables.clone() {
            let mut statement = self.conn.prepare_cached("SELECT id FROM kition_records WHERE table_id = ?1 AND deleted_at IS NULL")?;
            for id in statement.query_map([table], |row| row.get::<_, i64>(0))? {
                seeds.entry(id?).or_default().push(Seed::All);
            }
        }
        for table in self.primary_changed.clone() {
            let mut statement =
                self.conn.prepare_cached("SELECT DISTINCT from_record_id, from_field_id FROM kition_record_links WHERE to_table_id = ?1")?;
            let rows = statement.query_map([table], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
            for row in rows {
                let (record, link) = row?;
                seeds.entry(record).or_default().push(Seed::Link(link));
            }
        }
        let stored = file::get_meta(self.conn, CYCLES_KEY)?;
        if seeds.is_empty() && stored.is_none() {
            return Ok(());
        }
        let graph = graph(self)?;
        // Cycles over the whole document; a record whose cycle membership changed reads other
        // inputs now, so it is recomputed even when no value it reads changed.
        let cycles = if graph.has_cycles() { cycles(self, &graph)? } else { HashMap::new() };
        let labels = cycle_labels(&cycles);
        let before: BTreeMap<String, BTreeMap<String, String>> = stored.as_deref().and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or_default();
        if before != labels {
            let records: BTreeSet<&String> = before.keys().chain(labels.keys()).collect();
            for record in records {
                if before.get(record) != labels.get(record)
                    && let Ok(id) = record.parse::<i64>()
                {
                    seeds.entry(id).or_default().push(Seed::All);
                }
            }
            if labels.is_empty() {
                self.conn.execute("DELETE FROM kition_meta WHERE key = ?1", [CYCLES_KEY])?;
            } else {
                file::set_meta(self.conn, CYCLES_KEY, &serde_json::to_string(&labels)?)?;
            }
        }
        if seeds.is_empty() {
            return Ok(());
        }
        propagate(self, &graph, &cycles, seeds)
    }

    /// Writes a record's recomputed `values` over its row's values `before` (a row this
    /// projection created: `before` is empty and `created` holds the row's text). Answers the
    /// names whose values changed.
    pub(super) fn store_values(
        &mut self,
        id: i64,
        table: i64,
        key: &str,
        before: &Map<String, Value>,
        created: Option<&str>,
        values: Map<String, Value>,
    ) -> Result<HashSet<String>> {
        let changed = changed_names(before, &values);
        if changed.is_empty() {
            if created.is_some() {
                self.out.upserted.push((table, key.to_owned()));
            }
            return Ok(changed);
        }
        let encoded = Value::Object(values).to_string();
        if created == Some(encoded.as_str()) {
            self.out.upserted.push((table, key.to_owned()));
            return Ok(changed);
        }
        self.write_values(id, table, key, &encoded)?;
        Ok(changed)
    }

    /// Writes a record row's `values_json` (`encoded`), stamped with this projection's actor when
    /// the record's object changed, and reports the record upserted. Its `updated_at` is the
    /// replica's ([`super::times`]), which a recompute does not change.
    pub(super) fn write_values(&mut self, id: i64, table: i64, key: &str, encoded: &str) -> Result<()> {
        if self.touched.contains(&id) {
            self.conn
                .prepare_cached("UPDATE kition_records SET values_json = ?1, updated_by = ?2 WHERE id = ?3")?
                .execute(params![encoded, self.actor, id])?;
        } else {
            self.conn.prepare_cached("UPDATE kition_records SET values_json = ?1 WHERE id = ?2")?.execute(params![encoded, id])?;
        }
        self.out.upserted.push((table, key.to_owned()));
        Ok(())
    }
}

/// The names whose values differ between `before` and `values`: a missing value counts as null.
pub(crate) fn changed_names(before: &Map<String, Value>, values: &Map<String, Value>) -> HashSet<String> {
    let mut changed: HashSet<String> = HashSet::new();
    for (name, value) in values {
        if !json::equal(before.get(name).unwrap_or(&Value::Null), value) {
            changed.insert(name.clone());
        }
    }
    for (name, value) in before {
        if !values.contains_key(name) && !value.is_null() {
            changed.insert(name.clone());
        }
    }
    changed
}

impl DeriveSource for Projector<'_> {
    fn derive_field(&self, field_id: i64) -> Result<Option<Field>> {
        self.conn.derive_field(field_id)
    }

    fn link_target(&self, field_id: i64) -> Result<LinkTarget> {
        self.conn.link_target(field_id)
    }

    fn link_rows(&self, from_table: i64, from_record: i64, field_id: i64, target: i64) -> Result<Vec<(i64, String, String)>> {
        self.conn.link_rows(from_table, from_record, field_id, target)
    }

    fn linked_values(&self, record: i64, link_field: i64, ordered: bool) -> Result<Vec<(i64, String)>> {
        self.conn.linked_values(record, link_field, ordered)
    }
}

impl DeriveHost for Projector<'_> {
    fn live_tables(&self) -> Result<Vec<(i64, Option<i64>)>> {
        let mut statement = self.conn.prepare_cached("SELECT id, primary_field_id FROM kition_tables WHERE deleted_at IS NULL")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn derive_schema(&mut self, table: i64) -> Result<Rc<TableSchema>> {
        self.schema(table)
    }

    fn table_records(&self, table: i64) -> Result<Vec<i64>> {
        let mut statement = self.conn.prepare_cached("SELECT id FROM kition_records WHERE table_id = ?1 AND deleted_at IS NULL")?;
        let rows = statement.query_map([table], |row| row.get::<_, i64>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn record_row(&self, id: i64) -> Result<Option<(i64, String)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT table_id, row_key FROM kition_records WHERE id = ?1 AND deleted_at IS NULL")?
            .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?)
    }

    fn linkers(&self, table: i64, record: i64) -> Result<Vec<(i64, i64)>> {
        let mut statement =
            self.conn.prepare_cached("SELECT from_record_id, from_field_id FROM kition_record_links WHERE to_table_id = ?1 AND to_record_id = ?2")?;
        let rows = statement.query_map(params![table, record], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn field_links(&self, field: i64) -> Result<Vec<(i64, i64)>> {
        let mut statement = self.conn.prepare_cached("SELECT from_record_id, to_record_id FROM kition_record_links WHERE from_field_id = ?1")?;
        let rows =
            statement.query_map([field], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn begin_compute(&mut self, id: i64) -> Result<Option<String>> {
        self.recomputed += 1;
        Ok(self
            .conn
            .prepare_cached("SELECT values_json FROM kition_records WHERE id = ?1 AND deleted_at IS NULL")?
            .query_row([id], |row| row.get(0))
            .optional()?)
    }

    fn record_stored_values(&self, schema: &TableSchema, key: &str) -> Result<Map<String, Value>> {
        self.stored_values(schema, &ObjectId::from_string(key.to_owned()))
    }

    fn store_derived(&mut self, id: i64, table: i64, key: &str, current: String, values: Map<String, Value>) -> Result<HashSet<String>> {
        // A row this projection wrote holds its stored cells already; what it reads as changed is
        // everything, as for a row that held nothing.
        let created = self.created.contains(&id);
        let before = if created { Map::new() } else { json::object(&current) };
        self.store_values(id, table, key, &before, created.then_some(current.as_str()), values)
    }
}

/// Recomputes the derived values of every seeded record and of the records that read them, in
/// dependency order (see the module documentation).
pub(crate) fn propagate<H: DeriveHost>(host: &mut H, graph: &Graph, cycles: &Cycles, seeds: HashMap<i64, Vec<Seed>>) -> Result<()> {
    // Discovery.
    let mut nodes: HashMap<i64, Node> = HashMap::new();
    let mut queue: VecDeque<i64> = VecDeque::new();
    let mut dirty: HashSet<i64> = HashSet::new();
    let mut seeded: Vec<i64> = seeds.keys().copied().collect();
    seeded.sort_unstable();
    for id in seeded {
        let Some((table, key)) = host.record_row(id)? else {
            continue;
        };
        let mut names = NameSet::default();
        for seed in seeds.get(&id).into_iter().flatten() {
            names.merge(graph.seed_names(table, seed));
        }
        dirty.insert(id);
        nodes.insert(id, Node { table, key, names, out: Vec::new() });
        queue.push_back(id);
    }
    while let Some(id) = queue.pop_front() {
        let Some(names) = nodes.get(&id).map(|node| node.names.clone()) else {
            continue;
        };
        if names.is_empty() {
            continue;
        }
        let table = nodes.get(&id).map_or(0, |node| node.table);
        let linkers = host.linkers(table, id)?;
        let mut edges = Vec::new();
        for (record, link) in linkers {
            let read: HashSet<String> = graph
                .readers
                .get(&link)
                .into_iter()
                .flatten()
                .filter(|reader| reader.reads.matches(&names))
                .map(|reader| reader.name.clone())
                .collect();
            if read.is_empty() {
                continue;
            }
            edges.push((record, link));
            let (record_table, key) = match nodes.get(&record) {
                Some(node) => (node.table, None),
                None => match host.record_row(record)? {
                    Some((table, key)) => (table, Some(key)),
                    None => continue,
                },
            };
            let wanted = graph.closure(record_table, NameSet { all: false, names: read });
            let grew = match (nodes.get_mut(&record), key) {
                (Some(node), _) => node.names.merge(wanted),
                (None, Some(key)) => {
                    nodes.insert(record, Node { table: record_table, key, names: wanted, out: Vec::new() });
                    true
                }
                (None, None) => false,
            };
            if grew {
                queue.push_back(record);
            }
        }
        if let Some(node) = nodes.get_mut(&id) {
            for edge in edges {
                if !node.out.contains(&edge) {
                    node.out.push(edge);
                }
            }
        }
    }

    // Components, dependencies first.
    let mut ids: Vec<i64> = nodes.keys().copied().collect();
    ids.sort_unstable();
    let index: HashMap<i64, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let adjacency: Vec<Vec<usize>> = ids
        .iter()
        .map(|id| nodes.get(id).map(|node| node.out.iter().filter_map(|(record, _)| index.get(record).copied()).collect()).unwrap_or_default())
        .collect();
    let mut components = strongly_connected(&adjacency);
    components.reverse();

    let deriver = Deriver::new(true);
    for component in components {
        let members: Vec<i64> = component.iter().filter_map(|i| ids.get(*i).copied()).collect();
        let looped = match members.as_slice() {
            [single] => nodes.get(single).is_some_and(|node| node.out.iter().any(|(record, _)| record == single)),
            _ => true,
        };
        if !looped {
            let Some(id) = members.first().copied() else {
                continue;
            };
            if !dirty.contains(&id) {
                continue;
            }
            let changed = compute(host, &deriver, graph, &nodes, id, cycles)?;
            mark(&nodes, graph, id, &changed, &mut dirty);
            continue;
        }
        if !members.iter().any(|id| dirty.contains(id)) {
            continue;
        }
        let derived: usize =
            members.iter().filter_map(|id| nodes.get(id)).filter_map(|node| graph.info(node.table)).map(|info| info.derived.len()).sum();
        let mut changed: HashMap<i64, HashSet<String>> = HashMap::new();
        for _ in 0..=derived + 1 {
            let mut any = false;
            for id in &members {
                let names = compute(host, &deriver, graph, &nodes, *id, cycles)?;
                if !names.is_empty() {
                    any = true;
                    changed.entry(*id).or_default().extend(names);
                }
            }
            if !any {
                break;
            }
        }
        for id in &members {
            if let Some(names) = changed.get(id) {
                mark(&nodes, graph, *id, names, &mut dirty);
            }
        }
    }
    Ok(())
}

/// The derived-field dependencies of every live table.
pub(crate) fn graph<H: DeriveHost>(host: &mut H) -> Result<Graph> {
    let mut graph = Graph::default();
    let primaries: HashMap<i64, Option<i64>> = host.live_tables()?.into_iter().collect();
    let mut tables: Vec<i64> = primaries.keys().copied().collect();
    tables.sort_unstable();
    let mut schemas: Vec<(i64, Rc<TableSchema>)> = Vec::new();
    let mut field_table: HashMap<i64, i64> = HashMap::new();
    for table in &tables {
        let schema = host.derive_schema(*table)?;
        for field in &schema.fields {
            graph.field_names.insert(field.id, field.name.clone());
            field_table.insert(field.id, *table);
        }
        schemas.push((*table, schema));
    }
    for (table, schema) in &schemas {
        let mut info = TableInfo {
            primary: primaries
                .get(table)
                .copied()
                .flatten()
                .filter(|id| field_table.get(id) == Some(table))
                .and_then(|id| graph.field_names.get(&id).cloned()),
            ..TableInfo::default()
        };
        for field in &schema.fields {
            if !is_derived(field) {
                continue;
            }
            info.derived.insert(field.name.clone());
            let option = |key: &str| json::int_option(&field.options, key);
            let (link, reads) = match field.field_type.as_str() {
                "formula" => {
                    for name in formula_references(&field.formula) {
                        info.formula_readers.entry(name).or_default().push(field.name.clone());
                    }
                    continue;
                }
                "lookup" => {
                    let Some(name) = graph.field_names.get(&option("target_field_id")) else {
                        continue;
                    };
                    (option("link_field_id"), Reads::Name(name.clone()))
                }
                "rollup" => {
                    let aggregation = field.options.get("aggregation").and_then(Value::as_str).unwrap_or_default();
                    if aggregation.is_empty() {
                        continue;
                    }
                    let reads = match graph.field_names.get(&option("target_field_id")) {
                        Some(name) => Reads::Name(name.clone()),
                        None => Reads::Whole,
                    };
                    (option("link_field_id"), reads)
                }
                _ => {
                    // A chip shows the target table's primary field.
                    let target = option("target_table_id");
                    let Some(primary) = primaries.get(&target).copied().flatten().and_then(|id| graph.field_names.get(&id).cloned()) else {
                        continue;
                    };
                    (field.id, Reads::Name(primary))
                }
            };
            if link != 0 && field_table.get(&link) == Some(table) {
                graph.readers.entry(link).or_default().push(Reader { name: field.name.clone(), reads });
            }
        }
        graph.tables.insert(*table, info);
    }
    for (_, schema) in &schemas {
        for field in &schema.fields {
            graph.fields.insert(field.id, field.clone());
        }
    }
    // The field dependency graph, for its cycles.
    let mut ids: Vec<i64> = graph.fields.keys().copied().collect();
    ids.sort_unstable();
    let position: HashMap<i64, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let table_fields =
        |table: i64| -> Vec<usize> { ids.iter().enumerate().filter(|(_, id)| field_table.get(id) == Some(&table)).map(|(i, _)| i).collect() };
    let adjacency: Vec<Vec<usize>> = ids
        .iter()
        .map(|id| {
            let Some(field) = graph.fields.get(id) else {
                return Vec::new();
            };
            let table = field_table.get(id).copied().unwrap_or_default();
            let option = |key: &str| json::int_option(&field.options, key);
            let at = |id: i64| position.get(&id).copied();
            match field.field_type.as_str() {
                "formula" => {
                    let names = formula_references(&field.formula);
                    table_fields(table)
                        .into_iter()
                        .filter(|i| ids.get(*i).and_then(|id| graph.field_names.get(id)).is_some_and(|name| names.contains(name)))
                        .collect()
                }
                "lookup" => at(option("target_field_id")).into_iter().collect(),
                "rollup" => match at(option("target_field_id")) {
                    Some(target) => vec![target],
                    None => graph
                        .fields
                        .get(&option("link_field_id"))
                        .map(|link| table_fields(json::int_option(&link.options, "target_table_id")))
                        .unwrap_or_default(),
                },
                "link_to_record" => primaries.get(&option("target_table_id")).copied().flatten().and_then(at).into_iter().collect(),
                _ => Vec::new(),
            }
        })
        .collect();
    for (id, reads) in ids.iter().zip(&adjacency) {
        if !reads.is_empty() {
            graph.depends_on.insert(*id, reads.iter().filter_map(|i| ids.get(*i).copied()).collect());
        }
    }
    for component in strongly_connected(&adjacency) {
        if !circular(&component, &adjacency) {
            continue;
        }
        let members: Vec<i64> = component.iter().filter_map(|i| ids.get(*i).copied()).collect();
        for id in &members {
            if let Some(table) = field_table.get(id) {
                graph.cyclic_tables.insert(*table);
            }
        }
        graph.field_cycles.push(members);
    }
    Ok(graph)
}

/// The `(record, field)` pairs on a cycle, by record and field name, with a cycle id. Only
/// fields on a field-level cycle can be on one, so the graph covers those fields of every
/// record of their tables: a running total (circular per field) has no cycle, a lookup of
/// itself through records linking to each other has one.
pub(crate) fn cycles<H: DeriveHost>(host: &H, graph: &Graph) -> Result<Cycles> {
    let mut cycles: Cycles = HashMap::new();
    let mut next_cycle = 0;
    for members in &graph.field_cycles {
        // The member fields' names by table.
        let mut names: HashMap<i64, Vec<&Field>> = HashMap::new();
        for id in members {
            if let Some(field) = graph.fields.get(id) {
                names.entry(field.table_id).or_default().push(field);
            }
        }
        let mut keys: Vec<(i64, &Field)> = Vec::new();
        let mut record_table: HashMap<i64, i64> = HashMap::new();
        for (table, fields) in &names {
            for record in host.table_records(*table)? {
                record_table.insert(record, *table);
                for field in fields {
                    keys.push((record, field));
                }
            }
        }
        let index: HashMap<(i64, &str), usize> = keys.iter().enumerate().map(|(i, (record, field))| ((*record, field.name.as_str()), i)).collect();
        // Links of the member fields' link fields, by source record.
        let mut links: HashMap<i64, HashMap<i64, Vec<i64>>> = HashMap::new();
        for fields in names.values() {
            for field in fields {
                let link = if field.field_type == "link_to_record" { field.id } else { json::int_option(&field.options, "link_field_id") };
                if link == 0 || links.contains_key(&link) {
                    continue;
                }
                let mut by_source: HashMap<i64, Vec<i64>> = HashMap::new();
                for (from, to) in host.field_links(link)? {
                    by_source.entry(from).or_default().push(to);
                }
                links.insert(link, by_source);
            }
        }
        let empty = Vec::new();
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); keys.len()];
        for (i, (record, field)) in keys.iter().enumerate() {
            let option = |key: &str| json::int_option(&field.options, key);
            let linked = |link: i64| -> &Vec<i64> { links.get(&link).and_then(|by_source| by_source.get(record)).unwrap_or(&empty) };
            let member = |to: i64, name: &str| index.get(&(to, name)).copied();
            let mut targets: Vec<usize> = Vec::new();
            match field.field_type.as_str() {
                "formula" => {
                    for name in formula_references(&field.formula) {
                        targets.extend(member(*record, &name));
                    }
                }
                "lookup" | "rollup" => {
                    let target = graph.field_names.get(&option("target_field_id"));
                    for to in linked(option("link_field_id")) {
                        match target {
                            Some(name) => targets.extend(member(*to, name)),
                            None if field.field_type == "rollup" => {
                                let table = record_table.get(to).copied().unwrap_or_default();
                                for other in names.get(&table).into_iter().flatten() {
                                    targets.extend(member(*to, &other.name));
                                }
                            }
                            None => {}
                        }
                    }
                }
                _ => {
                    for to in linked(field.id) {
                        let primary = record_table.get(to).and_then(|table| graph.info(*table)).and_then(|info| info.primary.as_deref());
                        if let Some(primary) = primary {
                            targets.extend(member(*to, primary));
                        }
                    }
                }
            }
            if let Some(slot) = adjacency.get_mut(i) {
                *slot = targets;
            }
        }
        for component in strongly_connected(&adjacency) {
            if !circular(&component, &adjacency) {
                continue;
            }
            for i in component {
                if let Some((record, field)) = keys.get(i) {
                    cycles.entry(*record).or_default().insert(field.name.clone(), next_cycle);
                }
            }
            next_cycle += 1;
        }
    }
    Ok(cycles)
}

/// Recomputes one record and writes its values if they changed; answers the names whose
/// values changed.
fn compute<H: DeriveHost>(
    host: &mut H,
    deriver: &Deriver,
    graph: &Graph,
    nodes: &HashMap<i64, Node>,
    id: i64,
    cycles: &Cycles,
) -> Result<HashSet<String>> {
    let Some(current) = host.begin_compute(id)? else {
        return Ok(HashSet::new());
    };
    let Some(node) = nodes.get(&id) else {
        return Ok(HashSet::new());
    };
    let schema = host.derive_schema(node.table)?;
    let stored = host.record_stored_values(&schema, &node.key)?;
    let hidden = |record: i64, name: &str| -> Option<usize> { cycles.get(&record).and_then(|names| names.get(name)).copied() };
    let (mut values, _) = deriver.recompute_hiding(&*host, &schema.fields, id, &stored, &hidden)?;
    if schema.forward_formulas {
        let passes = graph.info(node.table).map_or(1, |info| info.derived.len());
        for _ in 1..passes.max(1) {
            let (again, changed) = deriver.recompute_hiding(&*host, &schema.fields, id, &values, &hidden)?;
            values = again;
            if !changed {
                break;
            }
        }
    }
    host.store_derived(id, node.table, &node.key, current, values)
}

/// Marks dirty the records reading a name of `changed` from `id`.
fn mark(nodes: &HashMap<i64, Node>, graph: &Graph, id: i64, changed: &HashSet<String>, dirty: &mut HashSet<i64>) {
    if changed.is_empty() {
        return;
    }
    let Some(node) = nodes.get(&id) else {
        return;
    };
    for (record, link) in &node.out {
        let reads = graph.readers.get(link).into_iter().flatten().any(|reader| reader.reads.matches_set(changed));
        if reads {
            dirty.insert(*record);
        }
    }
}

/// Each cycle's canonical label (its smallest `record:field` member), by record and field name,
/// as kept in `kition_meta` between projections.
pub(crate) fn cycle_labels(cycles: &HashMap<i64, HashMap<String, usize>>) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut smallest: HashMap<usize, (i64, &str)> = HashMap::new();
    for (record, names) in cycles {
        for (name, cycle) in names {
            let candidate = (*record, name.as_str());
            smallest
                .entry(*cycle)
                .and_modify(|current| {
                    if candidate < *current {
                        *current = candidate;
                    }
                })
                .or_insert(candidate);
        }
    }
    let mut labels: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (record, names) in cycles {
        for (name, cycle) in names {
            if let Some((first, field)) = smallest.get(cycle) {
                labels.entry(record.to_string()).or_default().insert(name.clone(), format!("{first}:{field}"));
            }
        }
    }
    labels
}

/// Whether a component is a cycle: more than one member, or one with an edge to itself.
fn circular(component: &[usize], adjacency: &[Vec<usize>]) -> bool {
    component.len() > 1 || component.first().is_some_and(|i| adjacency.get(*i).is_some_and(|next| next.contains(i)))
}

pub(crate) fn is_derived(field: &Field) -> bool {
    matches!(field.field_type.as_str(), "formula" | "lookup" | "rollup" | "link_to_record")
}

/// Strongly connected components (Tarjan, iterative), each finished after every component it
/// reaches: reversed, the list puts every component before the ones its edges point to.
pub(super) fn strongly_connected(adjacency: &[Vec<usize>]) -> Vec<Vec<usize>> {
    const UNSEEN: usize = usize::MAX;
    let count = adjacency.len();
    let mut order = vec![UNSEEN; count];
    let mut low = vec![0; count];
    let mut on_stack = vec![false; count];
    let mut stack: Vec<usize> = Vec::new();
    let mut components = Vec::new();
    let mut next = 0;
    for root in 0..count {
        if order.get(root) != Some(&UNSEEN) {
            continue;
        }
        // (node, index of the next edge to follow)
        let mut frames: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some(&(node, edge)) = frames.last() {
            if edge == 0 && order.get(node) == Some(&UNSEEN) {
                set(&mut order, node, next);
                set(&mut low, node, next);
                next += 1;
                stack.push(node);
                set(&mut on_stack, node, true);
            }
            let edges = adjacency.get(node).map_or(&[][..], Vec::as_slice);
            if let Some(&target) = edges.get(edge) {
                if let Some(frame) = frames.last_mut() {
                    frame.1 += 1;
                }
                if order.get(target) == Some(&UNSEEN) {
                    frames.push((target, 0));
                } else if on_stack.get(target) == Some(&true) {
                    let value = get(&low, node).min(get(&order, target));
                    set(&mut low, node, value);
                }
                continue;
            }
            frames.pop();
            if let Some(&(parent, _)) = frames.last() {
                let value = get(&low, parent).min(get(&low, node));
                set(&mut low, parent, value);
            }
            if get(&low, node) == get(&order, node) {
                let mut component = Vec::new();
                while let Some(member) = stack.pop() {
                    set(&mut on_stack, member, false);
                    component.push(member);
                    if member == node {
                        break;
                    }
                }
                components.push(component);
            }
        }
    }
    components
}

fn get<T: Copy + Default>(items: &[T], index: usize) -> T {
    items.get(index).copied().unwrap_or_default()
}

fn set<T>(items: &mut [T], index: usize, value: T) {
    if let Some(slot) = items.get_mut(index) {
        *slot = value;
    }
}

#[cfg(test)]
mod tests {
    use super::strongly_connected;

    #[test]
    fn components_come_after_what_they_reach() {
        // 0 -> 1 -> 2 -> 1, 2 -> 3, 4 alone.
        let adjacency = vec![vec![1], vec![2], vec![1, 3], vec![], vec![]];
        let mut components = strongly_connected(&adjacency);
        for component in &mut components {
            component.sort_unstable();
        }
        let position = |member: usize| components.iter().position(|component| component.contains(&member)).unwrap_or(usize::MAX);
        assert!(components.contains(&vec![1, 2]));
        assert!(position(3) < position(1));
        assert!(position(1) < position(0));
        assert_eq!(components.len(), 4);
    }

    #[test]
    fn long_chains_do_not_recurse() {
        let adjacency: Vec<Vec<usize>> = (0..100_000).map(|i| vec![i + 1]).chain([vec![]]).collect();
        assert_eq!(strongly_connected(&adjacency).len(), 100_001);
    }
}
