//! Opt-in benchmark of the in-memory index (plan 2026-12-06-table-no-sqlite, stage 2), not a
//! correctness test: at 10,000 and 100,000 records of 10 text fields, how long it takes to load
//! the KDM state from its content, build the index, sort by two keys and filter over the index, edit
//! one cell and paste 1,000, and write the document out. It prints a table and compares it with
//! the plan's gates (section 4), without enforcing them: a gate missed changes the design, it is
//! not a reason to fail CI on a shared, noisy machine.
//!
//! An edit is measured as the KDM state's transaction plus a full `Index::build` after it (the cost
//! of keeping the index current without an incremental apply), and, since stage 6a, plus
//! `Index::apply` of the transaction's changes instead: one cell, a 1,000-cell paste, and one
//! table, field or view edit (a table renamed, a field's title changed, a field added, a view
//! renamed, a column widened). "write" is the KDM state's content (`KdmState::content_snapshot`,
//! what `content.json` holds), not the `.ktable` ZIP.
//!
//! Since stage 6b the apply is `Index::apply_with_history` (what a `TableFile` runs: the index and
//! the record history it answers), and record and link edits are measured too: a record created
//! at the end and before the first, deleted and moved; then, with an Owners table of 100 records
//! every item links to (a lookup of the owner's name, a sum and a count of their scores, a formula
//! of Owners), a link changed, an owner's score and name changed (each owner is read by 1% of the
//! items: a derived recompute of that many records), an item's cell and a 1,000-cell paste in a
//! table with derived fields, an owner deleted, and a record created.
//!
//! Run in release (debug is much slower and not representative):
//!
//! ```sh
//! cargo test --release -p kition-table-file --test index_scale -- --ignored --nocapture
//! ```
//!
//! Since stage 7 a view is sorted as a `TableFile` sorts it (`TableFile::list_record_cells`,
//! which `Arranged::rebuild` reads): its cells with their sort keys from the index's cache, compared
//! with `collate::natural_cmp`. Measured the first time (every cell parsed and keyed), again
//! unchanged (nothing parsed), and after one cell's edit (that record parsed again).
//!
//! `INDEX_BENCH_SIZES=10000,50000` measures other sizes.

#![allow(clippy::disallowed_methods, reason = "native timing tests read the clock")]

use std::time::{Duration, Instant};

use kition_kdm::{ActorId, DocId, KdmState, ObjectId, Origin, Tx};
use kition_table_file::collate::natural_cmp;
use kition_table_file::index::Index;
use kition_table_file::kdm::model::{self, BaseSpec};
use kition_table_file::kdm::schema;
use kition_table_file::{FieldPatch, FieldSpec, TablePatch, TableSpec, ViewPatch, ViewSpec};
use serde_json::{Map, Value, json};

const FIELD_COUNT: usize = 10;
const CREATE_CHUNK: usize = 1_000;
const PASTE_CELLS: usize = 1_000;
/// Records of the Owners table every item links to.
const OWNERS: usize = 100;

type Edit<'e> = Box<dyn FnOnce(&mut Tx<'_>) -> kition_table_file::Result<()> + 'e>;

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn at<T, E: std::fmt::Display>(what: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("{what}: {err}"))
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
/// under a `system` origin; answers it, the table, its fields and its records, and the base.
fn build(count: usize) -> (KdmState, ObjectId, Vec<ObjectId>, Vec<ObjectId>, ObjectId) {
    let mut kdm_state = ok(KdmState::create(schema(), DocId::new(), ok(ActorId::from_u64(1))));
    let setup = Origin::system("bench-setup");
    let base = ok(model::transact(&mut kdm_state, &setup, |tx| model::create_base(tx, &BaseSpec { title: "Bench".into(), ..BaseSpec::default() })));
    let ids = ok(model::transact(&mut kdm_state, &setup, |tx| {
        model::create_table(tx, &base, &TableSpec { name: "Items".into(), fields: field_specs(), ..Default::default() }, None)
    }));
    let mut records = Vec::with_capacity(count);
    while records.len() < count {
        let chunk = CREATE_CHUNK.min(count - records.len());
        let rows: Vec<Map<String, Value>> = (0..chunk).map(|index| row(&ids.fields, records.len() + index)).collect();
        records.extend(ok(model::transact(&mut kdm_state, &setup, |tx| model::create_records(tx, &ids.table, None, &rows, 1, "bench"))));
    }
    (kdm_state, ids.table, ids.fields, records, base)
}

/// Runs each edit as one transaction of `person` and applies it to `index`, as a `TableFile`
/// does; adds each one's times to `applied`.
fn timed(
    kdm_state: &mut KdmState,
    index: &mut Index,
    person: &Origin,
    edits: Vec<(&'static str, Edit<'_>)>,
    applied: &mut Vec<(&'static str, Duration, Duration)>,
) {
    for (label, edit) in edits {
        let start = Instant::now();
        model::transact(kdm_state, person, edit).unwrap_or_else(|err| panic!("{label}: {err}"));
        let transaction = start.elapsed();
        let changes = kdm_state.take_changes();
        let start = Instant::now();
        index.apply_with_history(kdm_state, &changes).unwrap_or_else(|err| panic!("{label}, applied: {err}"));
        applied.push((label, transaction, start.elapsed()));
    }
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
    /// A view sorted as a `TableFile` sorts it: the first time, again unchanged, and after one
    /// cell's edit (the edit's transaction and apply not included); and how many rows it shows.
    sort_first: Duration,
    sort_again: Duration,
    sort_edited: Duration,
    sorted: usize,
    /// `Index::apply` after each edit (the transaction not included), with each edit's
    /// transaction: one cell, a paste, a table renamed, a field's title, a field added, a view
    /// renamed, a column widened.
    applied: Vec<(&'static str, Duration, Duration)>,
}

/// A field's text in a record's values.
fn text<'a>(values: &'a Map<String, Value>, name: &str) -> &'a str {
    values.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn bench_size(count: usize) -> Timings {
    let (kdm_state, table, fields, records, base) = build(count);
    let content = ok(kdm_state.content_snapshot());
    drop(kdm_state);

    // Load: the KDM state from its content, as opening a file will.
    let start = Instant::now();
    let mut kdm_state = ok(KdmState::load(schema(), &content, ok(ActorId::from_u64(2))));
    let load = start.elapsed();

    // Build the index.
    let start = Instant::now();
    let index = ok(Index::build(&kdm_state));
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

    // The same view sorted on the index's cached cells and sort keys.
    let mut index = index;
    let names: Vec<String> = ["field_1", "field_2", "field_3"].iter().map(|name| (*name).to_owned()).collect();
    let (sort_first, sorted) = sort_view(&index, table_id, &names);
    let (sort_again, again) = sort_view(&index, table_id, &names);
    assert_eq!(again, sorted, "the same view sorted again at {count}");
    let person = Origin::person("bench");
    let edited = records.get(count / 3).cloned().unwrap_or_else(|| panic!("no record to edit"));
    let group = fields.get(1).cloned().unwrap_or_else(|| panic!("no second field"));
    ok(model::transact(&mut kdm_state, &person, |tx| {
        model::set_cells(tx, &table, &edited, &Map::from_iter([(group.to_string(), Value::from("group 0"))]))
    }));
    let changes = kdm_state.take_changes();
    ok(index.apply_with_history(&kdm_state, &changes));
    let (sort_edited, _) = sort_view(&index, table_id, &names);
    drop(index);

    let cell = |field: &ObjectId, value: &str| Map::from_iter([(field.to_string(), Value::from(value))]);
    let first = records.first().cloned().unwrap_or_else(|| panic!("no records"));
    let field_0 = fields.first().cloned().unwrap_or_else(|| panic!("no fields"));
    let field_1 = fields.get(1).cloned().unwrap_or_else(|| panic!("no second field"));

    // One cell edit, then the index again.
    let start = Instant::now();
    ok(model::transact(&mut kdm_state, &person, |tx| model::set_cells(tx, &table, &first, &cell(&field_0, "edited"))));
    let edit = start.elapsed();
    let start = Instant::now();
    let index = ok(Index::build(&kdm_state));
    let edit_build = start.elapsed();
    drop(index);

    // A 1,000-cell paste: one column over 1,000 records, one transaction.
    let edits: Vec<(ObjectId, Map<String, Value>)> =
        records.iter().take(PASTE_CELLS).map(|record| (record.clone(), cell(&field_1, "pasted"))).collect();
    let start = Instant::now();
    ok(model::transact(&mut kdm_state, &person, |tx| model::set_cells_many(tx, &table, &edits)));
    let paste = start.elapsed();
    let start = Instant::now();
    let index = ok(Index::build(&kdm_state));
    let paste_build = start.elapsed();
    drop(index);

    // The same edits and table, field and view edits, each applied to the index it changes.
    let mut index = ok(Index::build(&kdm_state));
    let view = ok(model::transact(&mut kdm_state, &person, |tx| {
        model::create_view(tx, &table, &ViewSpec { title: "Grid 2".into(), ..ViewSpec::default() })
    }));
    let changes = kdm_state.take_changes();
    ok(index.apply(&kdm_state, &changes));
    let pasted: Vec<(ObjectId, Map<String, Value>)> =
        records.iter().skip(PASTE_CELLS).take(PASTE_CELLS).map(|record| (record.clone(), cell(&field_1, "pasted again"))).collect();
    let edits: Vec<(&'static str, Edit<'_>)> = vec![
        ("one cell", Box::new(|tx| model::set_cells(tx, &table, &first, &cell(&field_0, "edited again")))),
        ("1,000-cell paste", Box::new(|tx| model::set_cells_many(tx, &table, &pasted))),
        (
            "table renamed",
            Box::new(|tx| model::update_table(tx, &table, &TablePatch { title: Some("Things".into()), ..TablePatch::default() }, None)),
        ),
        ("field title", Box::new(|tx| model::update_field(tx, &field_1, &FieldPatch { title: Some("Group".into()), ..FieldPatch::default() }))),
        (
            "field added",
            Box::new(|tx| {
                model::create_field(tx, &table, &FieldSpec { title: "Extra".into(), field_type: "text".into(), ..FieldSpec::default() }).map(|_| ())
            }),
        ),
        ("view renamed", Box::new(|tx| model::update_view(tx, &view, &ViewPatch { title: Some("Wide".into()), ..ViewPatch::default() }))),
        ("column widened", Box::new(|tx| model::set_view_width(tx, &view, &field_0, 320))),
    ];
    let mut applied = Vec::new();
    timed(&mut kdm_state, &mut index, &person, edits, &mut applied);

    // Record edits.
    let last = records.last().cloned().unwrap_or_else(|| panic!("no records"));
    let middle = records.get(count / 2).cloned().unwrap_or_else(|| panic!("no middle record"));
    let fresh = [row(&fields, count)];
    let first_again = [row(&fields, count + 1)];
    let before_first = model::Anchor::Before(first.clone());
    let edits: Vec<(&'static str, Edit<'_>)> = vec![
        ("record created", Box::new(|tx| model::create_records(tx, &table, None, &fresh, 2, "bench").map(|_| ()))),
        ("record created first", Box::new(|tx| model::create_records(tx, &table, Some(&before_first), &first_again, 2, "bench").map(|_| ()))),
        ("record deleted", Box::new(|tx| model::delete_records(tx, &table, std::slice::from_ref(&last)).map(|_| ()))),
        ("record moved", Box::new(|tx| model::move_records(tx, &table, std::slice::from_ref(&middle), Some(&first)))),
    ];
    timed(&mut kdm_state, &mut index, &person, edits, &mut applied);

    // Derived values: Owners, every item linked to one of them, a lookup, a sum, a count and a
    // formula; set up untimed, then the index is built again.
    let setup = Origin::system("bench-setup");
    let owner_fields = vec![
        FieldSpec { name: "name".into(), title: "Name".into(), field_type: "text".into(), primary: true, ..FieldSpec::default() },
        FieldSpec { name: "score".into(), title: "Score".into(), field_type: "number".into(), ..FieldSpec::default() },
    ];
    let owners_ids = at(
        "create Owners",
        model::transact(&mut kdm_state, &setup, |tx| {
            model::create_table(tx, &base, &TableSpec { name: "Owners".into(), fields: owner_fields, ..TableSpec::default() }, None)
        }),
    );
    let owners_table = owners_ids.table.clone();
    let (owner_name, owner_score) = (owners_ids.fields.first().cloned(), owners_ids.fields.get(1).cloned());
    let (owner_name, owner_score) = (owner_name.unwrap_or_else(|| panic!("no name")), owner_score.unwrap_or_else(|| panic!("no score")));
    let owner_rows: Vec<Map<String, Value>> = (0..OWNERS)
        .map(|at| Map::from_iter([(owner_name.to_string(), Value::from(format!("owner {at}"))), (owner_score.to_string(), Value::from(at))]))
        .collect();
    let owners =
        at("create owners", model::transact(&mut kdm_state, &setup, |tx| model::create_records(tx, &owners_table, None, &owner_rows, 1, "bench")));
    let spec = |title: &str, field_type: &str, options: Value, formula: &str| FieldSpec {
        title: title.into(),
        field_type: field_type.into(),
        options,
        formula: formula.into(),
        ..FieldSpec::default()
    };
    let link = at(
        "create the link field",
        model::transact(&mut kdm_state, &setup, |tx| {
            model::create_field(tx, &table, &spec("Owner", "linkToRecord", json!({ "targetTable": owners_table.as_str() }), ""))
        }),
    );
    for start in (0..records.len()).step_by(CREATE_CHUNK) {
        let edits: Vec<(ObjectId, Vec<ObjectId>)> = records
            .iter()
            .enumerate()
            .skip(start)
            .take(CREATE_CHUNK)
            // The record deleted above is linked to nothing.
            .filter(|(_, record)| **record != last)
            .filter_map(|(at, record)| Some((record.clone(), vec![owners.get(at % OWNERS)?.clone()])))
            .collect();
        at("link the items", model::transact(&mut kdm_state, &setup, |tx| model::replace_links_many(tx, &link, &edits)));
    }
    let link_options = |target: &ObjectId, aggregation: Option<&str>| {
        let mut options = json!({ "linkField": link.as_str(), "targetField": target.as_str() });
        if let (Some(aggregation), Some(map)) = (aggregation, options.as_object_mut()) {
            map.insert("aggregation".into(), Value::from(aggregation));
        }
        options
    };
    at(
        "create the derived fields",
        model::transact(&mut kdm_state, &setup, |tx| {
            model::create_field(tx, &table, &spec("Owner name", "lookup", link_options(&owner_name, None), ""))?;
            model::create_field(tx, &table, &spec("Owner score", "rollup", link_options(&owner_score, Some("sum")), ""))?;
            model::create_field(tx, &table, &spec("Owner count", "rollup", link_options(&owner_name, Some("count")), ""))?;
            model::create_field(tx, &owners_table, &spec("Double", "formula", Value::Null, "{score} * 2")).map(|_| ())
        }),
    );
    kdm_state.take_changes();
    drop(index);
    let mut index = ok(Index::build(&kdm_state));

    let owner = |at: usize| owners.get(at).cloned().unwrap_or_else(|| panic!("no owner {at}"));
    let (owner_0, owner_1, owner_2) = (owner(0), owner(1), owner(2));
    let fifth = records.get(5).cloned().unwrap_or_else(|| panic!("no fifth record"));
    let pasted_derived: Vec<(ObjectId, Map<String, Value>)> =
        records.iter().skip(2 * PASTE_CELLS).take(PASTE_CELLS).map(|record| (record.clone(), cell(&field_1, "pasted, derived"))).collect();
    let derived_row = [row(&fields, count + 2)];
    let edits: Vec<(&'static str, Edit<'_>)> = vec![
        ("link changed", Box::new(|tx| model::replace_links(tx, &fifth, &link, std::slice::from_ref(&owner_1)))),
        (
            "owner score (derived)",
            Box::new(|tx| model::set_cells(tx, &owners_table, &owner_0, &Map::from_iter([(owner_score.to_string(), Value::from(1_000))]))),
        ),
        ("owner renamed (derived)", Box::new(|tx| model::set_cells(tx, &owners_table, &owner_0, &cell(&owner_name, "renamed owner")))),
        ("one cell, derived table", Box::new(|tx| model::set_cells(tx, &table, &first, &cell(&field_0, "edited, derived")))),
        ("1,000-cell paste, derived", Box::new(|tx| model::set_cells_many(tx, &table, &pasted_derived))),
        ("owner deleted (derived)", Box::new(|tx| model::delete_records(tx, &owners_table, std::slice::from_ref(&owner_2)).map(|_| ()))),
        ("record created, derived", Box::new(|tx| model::create_records(tx, &table, None, &derived_row, 2, "bench").map(|_| ()))),
    ];
    timed(&mut kdm_state, &mut index, &person, edits, &mut applied);
    drop(index);

    // Write: the document's content (`content.json`), not in a container.
    let start = Instant::now();
    let bytes = ok(kdm_state.content_snapshot());
    let write = start.elapsed();

    Timings {
        records: count,
        load,
        build,
        query,
        matched,
        edit,
        edit_build,
        paste,
        paste_build,
        write,
        written: bytes.len(),
        sort_first,
        sort_again,
        sort_edited,
        sorted,
        applied,
    }
}

/// The sort key of the cell at `at`; the empty key for none.
fn key(cells: &[kition_table_file::index::Cell], at: usize) -> &str {
    cells.get(at).map_or("", |cell| &cell.key)
}

/// A view of `table` sorted as a `TableFile` sorts it: the records whose `names[2]` is "tag 1",
/// by `names[0]` ascending and `names[1]` descending on the cells' sort keys, then by position
/// and id. Answers how long it took and how many rows it shows.
fn sort_view(index: &Index, table: i64, names: &[String]) -> (Duration, usize) {
    let start = Instant::now();
    let mut rows: Vec<_> = index
        .record_cells(table, names, None)
        .into_iter()
        .filter(|(_, cells)| cells.get(2).and_then(|cell| cell.value.as_ref()).and_then(Value::as_str) == Some("tag 1"))
        .map(|(record, cells)| (record.position, record.id, cells))
        .collect();
    rows.sort_by(|(a_position, a_id, a), (b_position, b_id, b)| {
        natural_cmp(key(a, 0), key(b, 0))
            .then_with(|| natural_cmp(key(b, 1), key(a, 1)))
            .then_with(|| a_position.cmp(b_position))
            .then_with(|| a_id.cmp(b_id))
    });
    (start.elapsed(), rows.len())
}

/// The benchmark's every step at a tiny size, in the normal test round, so it cannot rot unseen;
/// nothing about time is checked.
#[test]
fn index_scale_runs_at_a_tiny_size() {
    let t = bench_size(200);
    assert_eq!(t.records, 200);
    assert!(t.sorted > 0, "the sorted view shows records");
    assert!(t.applied.len() >= 18, "every edit ran: {:?}", t.applied.iter().map(|(label, ..)| *label).collect::<Vec<_>>());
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
    println!("(\"+ build\": a full Index::build after the transaction. \"write content\": KdmState::content_snapshot.)");
    println!();
    println!("{:>8} | {:>26} | {:>11} | {:>11}", "records", "edit", "tx", "apply");
    for t in &rows {
        for (label, transaction, apply) in &t.applied {
            println!("{:>8} | {:>26} | {:>11.2?} | {:>11.2?}", t.records, label, transaction, apply);
        }
    }
    println!();
    println!("(\"apply\": Index::apply_with_history. \"derived\": each owner is read by 1% of the items.)");
    println!();
    println!("{:>8} | {:>17} | {:>11} | {:>17}", "records", "sort first (rows)", "sort again", "after one edit");
    for t in &rows {
        println!("{:>8} | {:>9.2?} ({:>5}) | {:>11.2?} | {:>17.2?}", t.records, t.sort_first, t.sorted, t.sort_again, t.sort_edited);
    }
    println!();
    println!("(A view sorted on the index's cached cells and sort keys, as TableFile::list_record_cells answers them.)");
    println!();

    // The plan's gates (section 4), native; the page is 2-3 times slower.
    for t in &rows {
        match t.records {
            10_000 => {
                gate("build at 10k", t.build, Duration::from_millis(500), "build the index per table, lazily");
                gate("edit at 10k (tx + build)", t.edit + t.edit_build, Duration::from_millis(16), "Index::apply must be incremental");
                gate("1,000-cell paste at 10k (tx + build)", t.paste + t.paste_build, Duration::from_millis(100), "Index::apply must be incremental");
                for (label, transaction, apply) in &t.applied {
                    let limit = if label.contains("paste") { Duration::from_millis(100) } else { Duration::from_millis(16) };
                    gate(&format!("{label} at 10k (tx + apply)"), *transaction + *apply, limit, "Index::apply must touch less");
                }
            }
            100_000 => {
                gate("build at 100k", t.build, Duration::from_secs(3), "build the index per table, lazily");
                gate("sort + filter at 100k", t.query, Duration::from_millis(300), "cache sort keys");
                gate("sort again at 100k (cached keys)", t.sort_again, Duration::from_millis(300), "keep sorted rows, not only keys");
                gate("sort after one edit at 100k (cached keys)", t.sort_edited, Duration::from_millis(300), "keep sorted rows, not only keys");
            }
            _ => {}
        }
        let open = t.load + t.build;
        let share = t.load.as_secs_f64() / open.as_secs_f64().max(f64::MIN_POSITIVE);
        let verdict = if share > 0.5 { "MOST of opening: an SDK matter, stop and report" } else { "less than half of opening" };
        println!("[gate] KDM state load at {}: {:.0}% of load + build ({verdict})", t.records, share * 100.0);
    }
}

fn gate(label: &str, actual: Duration, limit: Duration, otherwise: &str) {
    if actual < limit {
        println!("[gate] {label}: {actual:.2?} (within {limit:?})");
    } else {
        println!("[gate] {label}: {actual:.2?} (OVER {limit:?}: {otherwise})");
    }
}
