//! Opt-in benchmark of the in-memory index (plan 2026-12-06-table-no-sqlite, stage 2), not a
//! correctness test: at 10,000 and 100,000 records of 10 text fields, how long it takes to load
//! the replica from its content, build the index, sort by two keys and filter over the index, edit
//! one cell and paste 1,000, and write the document out. It prints a table and compares it with
//! the plan's gates (section 4), without enforcing them: a gate missed changes the design, it is
//! not a reason to fail CI on a shared, noisy machine.
//!
//! There is no `Index::apply` yet (stage 6), so an edit is measured as the replica's transaction
//! plus a full `Index::build` after it: the cost of keeping the index current without an
//! incremental apply. There is no container yet either (stage 3): "write" is the replica's
//! content (`Replica::content_snapshot`, what `content.json` will hold), not the `.ktable` ZIP.
//!
//! Run in release (debug is much slower and not representative):
//!
//! ```sh
//! cargo test --release -p kition-table-file --test index_scale -- --ignored --nocapture
//! ```
//!
//! `INDEX_BENCH_SIZES=10000,50000` measures other sizes.

#![allow(clippy::disallowed_methods, reason = "native timing tests read the clock")]

use std::time::{Duration, Instant};

use kition_kdm::{ActorId, DocId, ObjectId, Origin, Replica};
use kition_table_file::index::Index;
use kition_table_file::kdm::model::{self, BaseSpec};
use kition_table_file::kdm::schema;
use kition_table_file::{FieldSpec, TableSpec};
use serde_json::{Map, Value};

const FIELD_COUNT: usize = 10;
const CREATE_CHUNK: usize = 1_000;
const PASTE_CELLS: usize = 1_000;

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn field_specs() -> Vec<FieldSpec> {
    (0..FIELD_COUNT)
        .map(|index| FieldSpec {
            name: format!("field_{index}"),
            title: format!("Field {index}"),
            field_type: "text".into(),
            primary: index == 0,
            required: index == 0,
            ..Default::default()
        })
        .collect()
}

/// A row keyed by field object id: `field_1` is one of 10 groups, `field_2` sorts within them,
/// `field_3` is what the filter reads.
fn row(fields: &[ObjectId], seed: usize) -> Map<String, Value> {
    fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let value = match index {
                1 => format!("group {}", seed % 10),
                2 => format!("{:08}", (seed * 7_919) % 1_000_003),
                3 => format!("tag {}", seed % 3),
                _ => format!("v{seed}-{index}"),
            };
            (field.to_string(), Value::from(value))
        })
        .collect()
}

/// A document of one table with [`FIELD_COUNT`] fields and `count` records, created in chunks
/// under a `system` origin; answers it, the table, its fields and its records.
fn build(count: usize) -> (Replica, ObjectId, Vec<ObjectId>, Vec<ObjectId>) {
    let mut replica = ok(Replica::create(schema(), DocId::new(), ok(ActorId::from_u64(1))));
    let setup = Origin::system("bench-setup");
    let base = ok(model::transact(&mut replica, &setup, |tx| model::create_base(tx, &BaseSpec { title: "Bench".into(), ..BaseSpec::default() })));
    let ids = ok(model::transact(&mut replica, &setup, |tx| {
        model::create_table(tx, &base, &TableSpec { name: "Items".into(), fields: field_specs(), ..Default::default() }, None)
    }));
    let mut records = Vec::with_capacity(count);
    while records.len() < count {
        let chunk = CREATE_CHUNK.min(count - records.len());
        let rows: Vec<Map<String, Value>> = (0..chunk).map(|index| row(&ids.fields, records.len() + index)).collect();
        records.extend(ok(model::transact(&mut replica, &setup, |tx| model::create_records(tx, &ids.table, None, &rows, 1, "bench"))));
    }
    (replica, ids.table, ids.fields, records)
}

#[derive(Debug, Default)]
struct Timings {
    records: usize,
    load: Duration,
    build: Duration,
    query: Duration,
    matched: usize,
    edit: Duration,
    edit_build: Duration,
    paste: Duration,
    paste_build: Duration,
    write: Duration,
    written: usize,
}

/// A field's text in a record's values.
fn text<'a>(values: &'a Map<String, Value>, name: &str) -> &'a str {
    values.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn bench_size(count: usize) -> Timings {
    let (replica, table, fields, records) = build(count);
    let content = ok(replica.content_snapshot());
    drop(replica);

    // Load: the replica from its content, as opening a file will.
    let start = Instant::now();
    let mut replica = ok(Replica::load(schema(), &content, ok(ActorId::from_u64(2))));
    let load = start.elapsed();

    // Build the index.
    let start = Instant::now();
    let index = ok(Index::build(&replica));
    let build = start.elapsed();
    let table_id = index.table_ids().id(&table).unwrap_or_else(|| panic!("the table has no id"));
    assert_eq!(index.records(table_id).count(), count, "records indexed at {count}");

    // A view's query over the index: filter (`field_3` is "tag 1"), then sort by `field_1`
    // ascending and `field_2` descending; values are parsed from the records' JSON text.
    let start = Instant::now();
    let mut rows: Vec<(Map<String, Value>, i64)> = index
        .records(table_id)
        .filter_map(|record| {
            let values: Map<String, Value> = serde_json::from_str(&record.values).ok()?;
            (text(&values, "field_3") == "tag 1").then_some((values, record.id))
        })
        .collect();
    rows.sort_by(|(a, a_id), (b, b_id)| {
        text(a, "field_1").cmp(text(b, "field_1")).then_with(|| text(b, "field_2").cmp(text(a, "field_2"))).then_with(|| a_id.cmp(b_id))
    });
    let query = start.elapsed();
    let matched = rows.len();
    drop(rows);
    drop(index);

    let person = Origin::person("bench");
    let cell = |field: &ObjectId, value: &str| Map::from_iter([(field.to_string(), Value::from(value))]);
    let first = records.first().cloned().unwrap_or_else(|| panic!("no records"));
    let field_0 = fields.first().cloned().unwrap_or_else(|| panic!("no fields"));
    let field_1 = fields.get(1).cloned().unwrap_or_else(|| panic!("no second field"));

    // One cell edit, then the index again.
    let start = Instant::now();
    ok(model::transact(&mut replica, &person, |tx| model::set_cells(tx, &table, &first, &cell(&field_0, "edited"))));
    let edit = start.elapsed();
    let start = Instant::now();
    let index = ok(Index::build(&replica));
    let edit_build = start.elapsed();
    drop(index);

    // A 1,000-cell paste: one column over 1,000 records, one transaction.
    let edits: Vec<(ObjectId, Map<String, Value>)> =
        records.iter().take(PASTE_CELLS).map(|record| (record.clone(), cell(&field_1, "pasted"))).collect();
    let start = Instant::now();
    ok(model::transact(&mut replica, &person, |tx| model::set_cells_many(tx, &table, &edits)));
    let paste = start.elapsed();
    let start = Instant::now();
    let index = ok(Index::build(&replica));
    let paste_build = start.elapsed();
    drop(index);

    // Write: the document's content (`content.json`), not yet in a container.
    let start = Instant::now();
    let bytes = ok(replica.content_snapshot());
    let write = start.elapsed();

    Timings { records: count, load, build, query, matched, edit, edit_build, paste, paste_build, write, written: bytes.len() }
}

#[test]
#[ignore]
fn index_scale() {
    let sizes: Vec<usize> = std::env::var("INDEX_BENCH_SIZES")
        .ok()
        .map(|sizes| sizes.split(',').filter_map(|size| size.trim().parse().ok()).collect())
        .filter(|sizes: &Vec<usize>| !sizes.is_empty())
        .unwrap_or_else(|| vec![10_000, 100_000]);
    let rows: Vec<Timings> = sizes.into_iter().map(bench_size).collect();

    println!();
    println!(
        "{:>8} | {:>11} | {:>11} | {:>17} | {:>10} | {:>11} | {:>10} | {:>11} | {:>16}",
        "records", "load", "build", "sort+filter", "edit tx", "+ build", "paste tx", "+ build", "write content",
    );
    for t in &rows {
        println!(
            "{:>8} | {:>11.2?} | {:>11.2?} | {:>9.2?} ({:>5}) | {:>10.2?} | {:>11.2?} | {:>10.2?} | {:>11.2?} | {:>8.2?} {:>5} KB",
            t.records,
            t.load,
            t.build,
            t.query,
            t.matched,
            t.edit,
            t.edit_build,
            t.paste,
            t.paste_build,
            t.write,
            t.written / 1024,
        );
    }
    println!();
    println!(
        "(\"+ build\": a full Index::build after the transaction; there is no Index::apply yet. \"write content\": Replica::content_snapshot, no container yet.)"
    );
    println!();

    // The plan's gates (section 4), native; the page is 2-3 times slower.
    for t in &rows {
        match t.records {
            10_000 => {
                gate("build at 10k", t.build, Duration::from_millis(500), "build the index per table, lazily");
                gate("edit at 10k (tx + build)", t.edit + t.edit_build, Duration::from_millis(16), "Index::apply must be incremental");
                gate("1,000-cell paste at 10k (tx + build)", t.paste + t.paste_build, Duration::from_millis(100), "Index::apply must be incremental");
            }
            100_000 => {
                gate("build at 100k", t.build, Duration::from_secs(3), "build the index per table, lazily");
                gate("sort + filter at 100k", t.query, Duration::from_millis(300), "cache sort keys");
            }
            _ => {}
        }
        let open = t.load + t.build;
        let share = t.load.as_secs_f64() / open.as_secs_f64().max(f64::MIN_POSITIVE);
        let verdict = if share > 0.5 { "MOST of opening: an SDK matter, stop and report" } else { "less than half of opening" };
        println!("[gate] replica load at {}: {:.0}% of load + build ({verdict})", t.records, share * 100.0);
    }
}

fn gate(label: &str, actual: Duration, limit: Duration, otherwise: &str) {
    if actual < limit {
        println!("[gate] {label}: {actual:.2?} (within {limit:?})");
    } else {
        println!("[gate] {label}: {actual:.2?} (OVER {limit:?}: {otherwise})");
    }
}
