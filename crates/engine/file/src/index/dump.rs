//! The index as text: for tests that check two indexes agree (one applied write by write, one
//! built from the same replica), line for line.
//!
//! One line per live table, field, view, record and link (by id), the order of each list, the
//! links by source and by target, and the field dependency graph. Rows' times are the replica's
//! (`createdAt`, `updatedAt`); actors are left out (an applied write names the one that wrote).
//! Each live view's configuration (fields by name and id) and column layouts follow its line.
//! Rows that are deleted are left out: an index keeps only their ids.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::Index;

/// The index as text (see the module documentation).
pub fn dump(index: &Index) -> String {
    let mut out = String::new();
    for row in index.tables.values() {
        table_line(
            &mut out,
            row.id,
            row.object.as_str(),
            &row.name,
            &row.title,
            &row.description,
            row.position,
            row.primary_field,
            &row.meta_json,
            [row.times.created_at, row.times.updated_at],
        );
    }
    order_line(&mut out, "tables", 0, &index.table_order);
    for row in index.fields.values() {
        let f = &row.field;
        field_line(
            &mut out,
            &FieldLine {
                id: f.id,
                object: row.object.as_str(),
                table: f.table_id,
                name: &f.name,
                title: &f.title,
                field_type: &f.field_type,
                flags: [f.required, f.unique, f.readonly, f.is_primary],
                position: f.order,
                options: &row.options_json,
                formula: &f.formula,
                ai_prompt: &f.ai_prompt,
                meta: &row.meta_json,
                times: [f.created_at, f.updated_at],
            },
        );
    }
    for row in index.views.values() {
        view_line(
            &mut out,
            row.id,
            row.object.as_str(),
            row.table,
            &row.title,
            &row.view_type,
            row.locked,
            row.position,
            [row.times.created_at, row.times.updated_at],
        );
        let state = index.view_state.get(&row.id);
        config_line(&mut out, row.id, state.map_or("{}", |state| state.config.as_str()));
        for (field, (visible, width, position, frozen)) in state.map(|state| &state.layout).into_iter().flatten() {
            layout_line(&mut out, row.id, *field, *visible, [*width, *position], *frozen);
        }
    }
    for row in index.records.iter().flatten() {
        record_line(&mut out, row.id, row.table, row.key.as_str(), row.position, [row.created_at, row.updated_at], &row.created_by, &row.values);
    }
    let empty = Vec::new();
    for table in index.tables.keys() {
        order_line(&mut out, "fields", *table, index.table_fields.get(table).unwrap_or(&empty));
        order_line(&mut out, "views", *table, index.table_views.get(table).unwrap_or(&empty));
        order_line(&mut out, "records", *table, index.table_records.get(table).unwrap_or(&empty));
    }
    for row in index.links.values() {
        link_line(&mut out, row.id, row.object.as_str(), [row.from_table, row.from, row.field, row.to_table, row.to]);
    }
    let from: BTreeMap<&(i64, i64), &Vec<i64>> = index.links_from.iter().collect();
    for ((record, field), links) in from {
        let _ = writeln!(out, "links from {record} {field} {links:?}");
    }
    let to: BTreeMap<&i64, &Vec<i64>> = index.links_to.iter().collect();
    for (record, links) in to {
        let _ = writeln!(out, "links to {record} {links:?}");
    }
    index.deps.dump(&mut out);
    out
}

#[allow(clippy::too_many_arguments, reason = "one line of a dump, column by column")]
fn table_line(
    out: &mut String,
    id: i64,
    object: &str,
    name: &str,
    title: &str,
    description: &str,
    position: i64,
    primary: Option<i64>,
    meta: &str,
    [created, updated]: [i64; 2],
) {
    let _ = writeln!(
        out,
        "table {id} object={object} name={name:?} title={title:?} description={description:?} position={position} primary={primary:?} meta={meta} \
         created_at={created} updated_at={updated}"
    );
}

struct FieldLine<'a> {
    id: i64,
    object: &'a str,
    table: i64,
    name: &'a str,
    title: &'a str,
    field_type: &'a str,
    /// required, unique, readonly, primary
    flags: [bool; 4],
    position: i64,
    options: &'a str,
    formula: &'a str,
    ai_prompt: &'a str,
    meta: &'a str,
    /// created, updated
    times: [i64; 2],
}

fn field_line(out: &mut String, f: &FieldLine<'_>) {
    let [required, unique, readonly, primary] = f.flags;
    let [created, updated] = f.times;
    let _ = writeln!(
        out,
        "field {} object={} table={} name={:?} title={:?} type={} required={required} unique={unique} readonly={readonly} primary={primary} \
         position={} options={} formula={:?} ai_prompt={:?} meta={} created_at={created} updated_at={updated}",
        f.id, f.object, f.table, f.name, f.title, f.field_type, f.position, f.options, f.formula, f.ai_prompt, f.meta
    );
}

#[allow(clippy::too_many_arguments, reason = "one line of a dump, column by column")]
fn view_line(
    out: &mut String,
    id: i64,
    object: &str,
    table: i64,
    title: &str,
    view_type: &str,
    locked: bool,
    position: i64,
    [created, updated]: [i64; 2],
) {
    let _ = writeln!(
        out,
        "view {id} object={object} table={table} title={title:?} type={view_type} locked={locked} position={position} created_at={created} \
         updated_at={updated}"
    );
}

#[allow(clippy::too_many_arguments, reason = "one line of a dump, column by column")]
fn record_line(out: &mut String, id: i64, table: i64, key: &str, position: i64, [created, updated]: [i64; 2], created_by: &str, values: &str) {
    let _ = writeln!(
        out,
        "record {id} table={table} key={key} position={position} created_at={created} updated_at={updated} created_by={created_by:?} values={values}"
    );
}

fn config_line(out: &mut String, view: i64, config: &str) {
    let _ = writeln!(out, "view {view} config={config}");
}

fn layout_line(out: &mut String, view: i64, field: i64, visible: bool, [width, position]: [i64; 2], frozen: bool) {
    let _ = writeln!(out, "view {view} column {field} visible={visible} width={width} position={position} frozen={frozen}");
}

fn link_line(out: &mut String, id: i64, object: &str, [from_table, from, field, to_table, to]: [i64; 5]) {
    let _ = writeln!(out, "link {id} object={object} from={from_table}/{from} field={field} to={to_table}/{to}");
}

fn order_line(out: &mut String, kind: &str, table: i64, ids: &[i64]) {
    let _ = writeln!(out, "order {kind} {table} {ids:?}");
}
