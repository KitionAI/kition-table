//! The index as text, and the relational projection of the same replica as the same text: for
//! tests that check the two agree, line for line.
//!
//! One line per live table, field, view, record and link (by id), the order of each list, the
//! links by source and by target, and the field dependency graph. Rows' times are the replica's
//! (`createdAt`, `updatedAt`); actors are left out (a projection stamps the one that wrote).
//! Each live view's configuration (fields by name and id) and column layouts follow its line.
//! Rows that are deleted are left out: an index keeps only their ids.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kition_kdm::Replica;
use rusqlite::Connection;

use super::Index;
use crate::kdm::project;
use crate::{Result, TableFile, file};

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

/// What a rebuild of the relational projection of `replica` into an empty file holds, as
/// [`dump`] writes an index.
pub fn sql_dump(replica: &Replica) -> Result<String> {
    let mut conn = Connection::open_in_memory()?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    file::create_schema(&mut conn)?;
    let tx = conn.transaction()?;
    file::set_meta(&tx, "document_id", &replica.doc_id().to_string())?;
    project::rebuild(&tx, replica, 0)?;
    tx.commit()?;
    projection_dump(&conn, replica)
}

/// What the relational projection of an open file holds now, as [`dump`] writes an index: for
/// comparing it with the file's own index ([`TableFile::index`]) after writes.
pub fn file_sql_dump(file: &TableFile) -> Result<String> {
    projection_dump(file.conn(), file.replica())
}

/// What the relational projection in `conn` holds, `replica` being the replica it projects, as
/// [`dump`] writes an index.
pub fn connection_sql_dump(conn: &Connection, replica: &Replica) -> Result<String> {
    projection_dump(conn, replica)
}

/// Every row of the relational record history (`kition_record_history`) of a [`TableFile`]'s
/// session, oldest first: what the session's own history ([`crate::session::Session::history`])
/// must equal.
pub fn file_sql_history(file: &TableFile) -> Result<Vec<crate::HistoryEntry>> {
    crate::history::all_rows(file.conn())
}

fn projection_dump(conn: &Connection, replica: &Replica) -> Result<String> {
    let mut out = String::new();
    let mut statement = conn.prepare(
        "SELECT id, kdm_id, name, title, description, position, primary_field_id, meta_json, created_at, updated_at FROM kition_tables \
         WHERE deleted_at IS NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut tables = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let object: Option<String> = row.get(1)?;
        let (name, title, description): (String, String, String) = (row.get(2)?, row.get(3)?, row.get(4)?);
        let meta: String = row.get(7)?;
        table_line(
            &mut out,
            id,
            object.as_deref().unwrap_or_default(),
            &name,
            &title,
            &description,
            row.get(5)?,
            row.get(6)?,
            &meta,
            [row.get(8)?, row.get(9)?],
        );
        tables.push(id);
    }
    let order = |sql: &str, table: Option<i64>| -> Result<Vec<i64>> {
        let mut statement = conn.prepare(sql)?;
        let ids = match table {
            Some(table) => statement.query_map([table], |row| row.get(0))?.collect::<std::result::Result<Vec<i64>, _>>()?,
            None => statement.query_map([], |row| row.get(0))?.collect::<std::result::Result<Vec<i64>, _>>()?,
        };
        Ok(ids)
    };
    order_line(&mut out, "tables", 0, &order("SELECT id FROM kition_tables WHERE deleted_at IS NULL ORDER BY position, id", None)?);
    let mut statement = conn.prepare(
        "SELECT id, kdm_id, table_id, name, title, type, required, unique_value, readonly, is_primary, position, options_json, formula, \
         ai_prompt, meta_json, created_at, updated_at FROM kition_fields WHERE deleted_at IS NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let object: Option<String> = row.get(1)?;
        let texts: [String; 7] = [row.get(3)?, row.get(4)?, row.get(5)?, row.get(11)?, row.get(12)?, row.get(13)?, row.get(14)?];
        let [name, title, field_type, options, formula, ai_prompt, meta] = &texts;
        field_line(
            &mut out,
            &FieldLine {
                id: row.get(0)?,
                object: object.as_deref().unwrap_or_default(),
                table: row.get(2)?,
                name,
                title,
                field_type,
                flags: [row.get::<_, i64>(6)? != 0, row.get::<_, i64>(7)? != 0, row.get::<_, i64>(8)? != 0, row.get::<_, i64>(9)? != 0],
                position: row.get(10)?,
                options,
                formula,
                ai_prompt,
                meta,
                times: [row.get(15)?, row.get(16)?],
            },
        );
    }
    let mut statement = conn.prepare(
        "SELECT id, kdm_id, table_id, title, type, locked, position, created_at, updated_at, config_json FROM kition_views \
         WHERE deleted_at IS NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut layouts =
        conn.prepare("SELECT field_id, visible, width, position, frozen FROM kition_view_fields WHERE view_id = ?1 ORDER BY field_id")?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let object: Option<String> = row.get(1)?;
        let (title, view_type, config): (String, String, String) = (row.get(3)?, row.get(4)?, row.get(9)?);
        view_line(
            &mut out,
            id,
            object.as_deref().unwrap_or_default(),
            row.get(2)?,
            &title,
            &view_type,
            row.get::<_, i64>(5)? != 0,
            row.get(6)?,
            [row.get(7)?, row.get(8)?],
        );
        config_line(&mut out, id, &config);
        let mut fields = layouts.query([id])?;
        while let Some(field) = fields.next()? {
            layout_line(&mut out, id, field.get(0)?, field.get::<_, i64>(1)? != 0, [field.get(2)?, field.get(3)?], field.get::<_, i64>(4)? != 0);
        }
    }
    let mut statement = conn.prepare(
        "SELECT id, table_id, row_key, position, created_at, created_by, values_json, updated_at FROM kition_records WHERE deleted_at IS NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (key, created_by, values): (String, String, String) = (row.get(2)?, row.get(5)?, row.get(6)?);
        record_line(&mut out, row.get(0)?, row.get(1)?, &key, row.get(3)?, [row.get(4)?, row.get(7)?], &created_by, &values);
    }
    for table in &tables {
        let of = |kind: &str| format!("SELECT id FROM {kind} WHERE table_id = ?1 AND deleted_at IS NULL ORDER BY position, id");
        order_line(&mut out, "fields", *table, &order(&of("kition_fields"), Some(*table))?);
        order_line(&mut out, "views", *table, &order(&of("kition_views"), Some(*table))?);
        order_line(&mut out, "records", *table, &order(&of("kition_records"), Some(*table))?);
    }
    let mut statement = conn
        .prepare("SELECT id, kdm_id, from_table_id, from_record_id, from_field_id, to_table_id, to_record_id FROM kition_record_links ORDER BY id")?;
    let mut rows = statement.query([])?;
    let mut from: BTreeMap<(i64, i64), Vec<i64>> = BTreeMap::new();
    let mut to: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let object: Option<String> = row.get(1)?;
        let (from_table, from_record, field, to_table, to_record) = (row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?);
        link_line(&mut out, id, object.as_deref().unwrap_or_default(), [from_table, from_record, field, to_table, to_record]);
        from.entry((from_record, field)).or_default().push(id);
        to.entry(to_record).or_default().push(id);
    }
    for ((record, field), links) in &from {
        let _ = writeln!(out, "links from {record} {field} {links:?}");
    }
    for (record, links) in &to {
        let _ = writeln!(out, "links to {record} {links:?}");
    }
    project::projected_graph(conn, replica)?.dump(&mut out);
    Ok(out)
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
