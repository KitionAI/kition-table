//! What the picture shows, read from the document: the table and view the editor opens (its first
//! table and that table's first view) or the ones [`Shown`] names, with the view's records
//! filtered, sorted and grouped as the editor does, or a dashboard.
//!
//! The view's filter, sorts and groups are the kit's one arrangement (`kition-table-arrange`), the
//! same the editor and the agent's `read` show; its layout comes from the editor's config keys
//! (`hiddenFieldNames`, `rowHeight`, `frozenColumnCount`) and the engine's
//! (`tableView.setField`).

use std::cmp::Ordering;
use std::collections::HashMap;

use kition_table_arrange::filter::day_of;
use kition_table_arrange::{Arranged, Arrangement};
use kition_table_file::{Dashboard, Field, Record, Table, TableFile, View, cell_text_in, date_wall, is_date_type};
use kition_time::Zone;
use serde_json::{Map, Value};

use crate::format::{display, natural_cmp};

/// Which table, view or dashboard the picture shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The table (default: the first).
    pub table: Option<i64>,
    /// The view of that table (default: its first view).
    pub view: Option<i64>,
    /// A dashboard instead of a table.
    pub dashboard: Option<String>,
    /// Every field and record in order, without the view's settings (a diagnostic's preview).
    pub plain: bool,
    /// Only the records at these positions of the table or view, counted from 1, both included.
    pub rows: Option<(usize, usize)>,
}

/// The most records a picture lays out.
pub const MAX_RECORDS: usize = 400;

/// A tab of the tab bar.
#[derive(Clone, Debug)]
pub struct Tab {
    pub title: String,
    pub dashboard: bool,
    pub active: bool,
}

/// A shown column: a field and its width in the view.
#[derive(Clone, Debug)]
pub struct Column {
    pub field: Field,
    pub width: f64,
}

/// A table as the view shows it.
#[derive(Clone, Debug)]
pub struct TableShown {
    pub table: Table,
    /// `None` for a plain picture.
    pub view: Option<View>,
    /// The table's fields, in order.
    pub fields: Vec<Field>,
    /// The visible fields with their widths.
    pub columns: Vec<Column>,
    /// The records the view shows, in its order (at most [`MAX_RECORDS`]).
    pub records: Vec<Record>,
    /// The position of the first of `records` among the records the view shows, from 1.
    pub first: usize,
    /// Whether `records` are a range of rows [`Shown::rows`] asked for.
    pub windowed: bool,
    /// How many records the view shows in all.
    pub shown: usize,
    /// How many records the table has.
    pub total: usize,
    /// The fields the view groups by, outermost first.
    pub groups: Vec<Field>,
    /// The fields it sorts by.
    pub sorts: Vec<Field>,
    /// How many filter conditions apply.
    pub filters: usize,
    /// Rows' height in pixels.
    pub row_height: f64,
    /// How many columns the grid freezes at its left.
    pub frozen: usize,
    /// A kanban view's column field.
    pub board_field: Option<Field>,
    /// A gallery view's cover field.
    pub cover_field: Option<Field>,
}

/// A dashboard and the data it reads.
#[derive(Clone, Debug)]
pub struct DashboardShown {
    pub dashboard: Dashboard,
    pub fields: Vec<Field>,
    pub records: Vec<Record>,
}

/// What the picture shows below its tab bar.
#[derive(Clone, Debug)]
pub enum Content {
    /// A document without tables.
    Empty,
    Table(Box<TableShown>),
    Dashboard(Box<DashboardShown>),
}

/// The tab bar and what is shown.
#[derive(Clone, Debug)]
pub struct Document {
    pub tabs: Vec<Tab>,
    pub content: Content,
}

fn failed(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Reads what `shown` names. A table, view or dashboard it names that does not exist is an error.
pub fn read(file: &TableFile, shown: &Shown) -> Result<Document, String> {
    let tables = file.list_tables().map_err(failed)?;
    let dashboards = file.list_dashboards().map_err(failed)?;
    if let Some(id) = &shown.dashboard {
        let dashboard = dashboards.iter().find(|dashboard| &dashboard.id == id).cloned().ok_or_else(|| format!("not found: dashboard {id}"))?;
        let tabs = tabs(&tables, &dashboards, None, Some(id));
        let source = dashboard.config.get("sourceTable").and_then(Value::as_i64);
        let (fields, records) = match source.and_then(|id| tables.iter().find(|table| table.id == id)) {
            Some(table) => (table.fields.clone(), file.list_records(table.id).map_err(failed)?),
            None => (Vec::new(), Vec::new()),
        };
        return Ok(Document { tabs, content: Content::Dashboard(Box::new(DashboardShown { dashboard, fields, records })) });
    }
    let table = match shown.table {
        Some(id) => Some(tables.iter().find(|table| table.id == id).ok_or_else(|| format!("not found: table {id}"))?),
        None => tables.first(),
    };
    let Some(table) = table else {
        return Ok(Document { tabs: tabs(&tables, &dashboards, None, None), content: Content::Empty });
    };
    let view = if shown.plain {
        None
    } else {
        match shown.view {
            Some(id) => {
                Some(table.views.iter().find(|view| view.id == id).ok_or_else(|| format!("not found: view {id} of table {}", table.id))?.clone())
            }
            None => table.views.first().cloned(),
        }
    };
    let shown_table = arrange(file, table, view, shown.rows)?;
    Ok(Document { tabs: tabs(&tables, &dashboards, Some(table.id), None), content: Content::Table(Box::new(shown_table)) })
}

fn tabs(tables: &[Table], dashboards: &[Dashboard], table: Option<i64>, dashboard: Option<&String>) -> Vec<Tab> {
    let mut tabs: Vec<Tab> = tables.iter().map(|t| Tab { title: t.title.clone(), dashboard: false, active: Some(t.id) == table }).collect();
    tabs.extend(dashboards.iter().map(|d| Tab { title: d.name.clone(), dashboard: true, active: Some(&d.id) == dashboard }));
    tabs
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

/// The view's settings applied to the table's records. The records are arranged reading only
/// the cells the view's filter and order need ([`Arranged`]); only the ones the picture lays out
/// are read whole, so a picture of a large table does not parse every record.
fn arrange(file: &TableFile, table: &Table, view: Option<View>, rows: Option<(usize, usize)>) -> Result<TableShown, String> {
    let fields = table.fields.clone();
    let empty = Map::new();
    let config = view.as_ref().map_or(&empty, |view| &view.config);
    let view_fields = match &view {
        Some(view) => file.list_view_fields(view.id).map_err(failed)?,
        None => Vec::new(),
    };
    let hidden = strings(config.get("hiddenFieldNames"));
    let columns: Vec<Column> = fields
        .iter()
        .filter(|field| !hidden.contains(&field.name))
        .filter(|field| view_fields.iter().find(|layout| layout.field_id == field.id).is_none_or(|layout| layout.visible))
        .map(|field| {
            let width = view_fields.iter().find(|layout| layout.field_id == field.id).map(|layout| layout.width).filter(|width| *width > 0);
            Column { field: field.clone(), width: width.map_or(DEFAULT_WIDTH, |width| width as f64) }
        })
        .collect();

    let arrangement = Arrangement::of(file, &fields, view.as_ref())?;
    let filters = arrangement.filters();
    let arranged = Arranged::new(file, table.id, &fields, &arrangement, "")?;
    let total = arranged.total();
    let groups: Vec<&Field> = arrangement.groups.iter().map(|(field, _)| field).collect();
    let sorts: Vec<&Field> = arrangement.sorts.iter().map(|(field, _)| field).collect();
    let ids: Vec<i64> = arranged.ids().collect();
    let shown = ids.len();
    let (first, count) = match rows {
        Some((from, to)) if from == 0 || to < from || from > shown.max(1) => {
            return Err(format!("not found: rows {from} to {to}: the rows are counted from 1, and {shown} records are shown"));
        }
        Some((from, to)) => (from, to + 1 - from),
        None => (1, shown),
    };
    let records = ids
        .iter()
        .skip(first - 1)
        .take(count.min(MAX_RECORDS))
        .map(|id| file.get_record(table.id, *id).map_err(failed))
        .collect::<Result<Vec<Record>, String>>()?;

    let row_height = f64::from(kition_table_grid::row_height(config.get("rowHeight").and_then(Value::as_str)));
    // The editor freezes the first column unless the view says otherwise.
    let frozen = config.get("frozenColumnCount").and_then(Value::as_u64).map_or(1, |count| count as usize);
    let primary = fields.iter().find(|field| field.is_primary).or_else(|| fields.first());
    let board_field = groups.first().copied().or_else(|| fields.iter().find(|field| field.field_type == "singleSelect")).or(primary).cloned();
    let cover_field = config
        .get("coverFieldName")
        .and_then(Value::as_str)
        .and_then(|name| fields.iter().find(|field| field.name == name))
        .or_else(|| fields.iter().find(|field| field.field_type == "attachment"))
        .or_else(|| fields.iter().find(|field| field.field_type == "url"))
        .cloned();
    Ok(TableShown {
        table: table.clone(),
        view,
        columns,
        records,
        first,
        windowed: rows.is_some(),
        shown,
        total,
        groups: groups.into_iter().cloned().collect(),
        sorts: sorts.into_iter().cloned().collect(),
        filters,
        row_height,
        frozen,
        board_field,
        cover_field,
        fields,
    })
}

/// A column's width when the view sets none, as the editor's grid draws it.
pub const DEFAULT_WIDTH: f64 = kition_table_grid::DEFAULT_WIDTH as f64;

/// A dashboard widget's answer, as the editor's dashboard computes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Metric(f64),
    Series(Vec<(String, f64)>),
    Rows { columns: Vec<(String, String)>, rows: Vec<Map<String, Value>> },
}

/// Whether a widget's filter finds `wanted` in the cell `value` of `field`: in a date field the day
/// the picture shows (in UTC), in any other the same value.
fn is_value(field: Option<&Field>, value: &Value, wanted: &Value) -> bool {
    let day = |value: &Value| field.filter(|field| is_date_type(&field.field_type)).and_then(|_| day_of(value, &Zone::default()));
    match (day(value), day(wanted)) {
        (Some(shown), Some(wanted)) => shown == wanted,
        _ => value == wanted,
    }
}

/// What a widget shows of `records`.
pub fn answer(widget: &Value, fields: &[Field], records: &[Record]) -> Answer {
    let query = widget.get("query").cloned().unwrap_or(Value::Null);
    let filtered: Vec<&Record> = records
        .iter()
        .filter(|record| {
            query.get("filters").and_then(Value::as_array).into_iter().flatten().all(|filter| {
                let name = filter.get("fieldName").and_then(Value::as_str).unwrap_or_default();
                let field = fields.iter().find(|field| field.name == name);
                let value = record.values.get(name).unwrap_or(&Value::Null);
                let wanted = filter.get("value").unwrap_or(&Value::Null);
                match filter.get("operator").and_then(Value::as_str).unwrap_or_default() {
                    "is" => is_value(field, value, wanted),
                    "isNot" => !is_value(field, value, wanted),
                    "isNotEmpty" => crate::format::truthy(value),
                    "isEmpty" => !crate::format::truthy(value),
                    _ => true,
                }
            })
        })
        .collect();
    let kind = widget.get("kind").and_then(Value::as_str).unwrap_or_default();
    if kind == "table" {
        let wanted = strings(query.get("columns"));
        let columns = fields.iter().filter(|field| wanted.contains(&field.name)).map(|field| (field.name.clone(), field.title.clone())).collect();
        let limit = query.get("limit").and_then(Value::as_u64).filter(|limit| *limit > 0).unwrap_or(10) as usize;
        return Answer::Rows { columns, rows: filtered.iter().take(limit).map(|record| record.values.clone()).collect() };
    }
    let counted = query.get("aggregation").and_then(Value::as_str) == Some("countTrue");
    let field_name = query.get("fieldName").and_then(Value::as_str).unwrap_or_default();
    let weight = |record: &Record| {
        if counted { f64::from(u8::from(crate::format::truthy(record.values.get(field_name).unwrap_or(&Value::Null)))) } else { 1.0 }
    };
    let Some(group) = query.get("groupByFieldName").and_then(Value::as_str).filter(|name| !name.is_empty()) else {
        return Answer::Metric(filtered.iter().map(|record| weight(record)).sum());
    };
    let group_field = fields.iter().find(|field| field.name == group);
    let mut counts: Vec<(String, f64)> = Vec::new();
    // The earliest date of each group, which a line follows: its label may start with the day or the month.
    let mut dates: HashMap<String, i64> = HashMap::new();
    for record in &filtered {
        let value = record.values.get(group);
        let label = match value {
            None | Some(Value::Null) => "Empty".to_owned(),
            Some(Value::String(text)) if text.is_empty() => "Empty".to_owned(),
            Some(Value::Array(items)) => {
                let joined = items.iter().map(|item| display(Some(item))).collect::<Vec<_>>().join(", ");
                if joined.is_empty() { "Empty".to_owned() } else { joined }
            }
            Some(Value::Object(_)) => "Attachment".to_owned(),
            // In a date field, what the cell shows (in UTC, as the picture draws it).
            Some(_) => group_field.map_or_else(|| display(value), |field| cell_text_in(field, value, &Zone::default())),
        };
        let date = value.filter(|_| group_field.is_some_and(|field| is_date_type(&field.field_type)));
        if let Some((wall, _)) = date.and_then(|value| date_wall(value, &Zone::default())) {
            dates.entry(label.clone()).and_modify(|first| *first = wall.min(*first)).or_insert(wall);
        }
        match counts.iter_mut().find(|(known, _)| *known == label) {
            Some((_, count)) => *count += weight(record),
            None => counts.push((label, weight(record))),
        }
    }
    let order = strings(widget.get("config").and_then(|config| config.get("categoryOrder")));
    let line = kind == "line";
    counts.sort_by(|(a, va), (b, vb)| {
        let (ia, ib) = (order.iter().position(|label| label == a), order.iter().position(|label| label == b));
        if ia.is_some() || ib.is_some() {
            return ia.unwrap_or(usize::MAX).cmp(&ib.unwrap_or(usize::MAX));
        }
        if line {
            let date = |label: &String| dates.get(label).copied().unwrap_or(i64::MAX);
            return date(a).cmp(&date(b)).then_with(|| natural_cmp(a, b));
        }
        vb.partial_cmp(va).unwrap_or(Ordering::Equal).then_with(|| a.cmp(b))
    });
    Answer::Series(counts)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A widget's filter by day counts a time on the day the picture shows it, UTC's, and takes a day
    /// or a time to compare with; any other field compares its value (case
    /// regressions/issue-search-shown-date).
    #[test]
    fn a_widget_s_filter_by_day_counts_the_times_of_that_day() {
        let field = |name: &str, kind: &str| Field { name: name.into(), field_type: kind.into(), ..Field::default() };
        let fields = [field("at", "datetime"), field("note", "text")];
        let records: Vec<Record> = ["2026-12-25T23:00:00Z", "2026-12-26T02:00:00+08:00", "2026-12-26T09:00:00Z", "soon"]
            .iter()
            .map(|at| Record {
                id: 0,
                document_id: String::new(),
                table_id: 0,
                row_key: String::new(),
                order: 0,
                values: Map::from_iter([("at".to_owned(), json!(at)), ("note".to_owned(), json!(at))]),
                created_at: 0,
                updated_at: 0,
            })
            .collect();
        let count = |name: &str, operator: &str, value: Value| {
            let filters = json!([{ "fieldName": name, "operator": operator, "value": value }]);
            answer(&json!({ "kind": "metric", "query": { "aggregation": "count", "filters": filters } }), &fields, &records)
        };
        assert_eq!(count("at", "is", json!("2026-12-25")), Answer::Metric(2.0));
        assert_eq!(count("at", "isNot", json!("2026-12-25")), Answer::Metric(2.0));
        assert_eq!(count("at", "is", json!("2026-12-26T10:00:00Z")), Answer::Metric(1.0));
        assert_eq!(count("at", "is", json!("soon")), Answer::Metric(1.0));
        assert_eq!(count("note", "is", json!("2026-12-25")), Answer::Metric(0.0));
    }

    /// A chart over a date field names its groups as the cells show them and counts together what they
    /// show alike; a line goes through them in time, whatever the format starts with (case
    /// regressions/issue-chart-dates-as-shown).
    #[test]
    fn a_chart_groups_dates_as_their_cells_show_them() {
        let options = Map::from_iter([("dateFormat".to_owned(), json!("dayMonthYearSlash"))]);
        let fields = [Field { name: "at".into(), field_type: "datetime".into(), options, ..Field::default() }];
        let records: Vec<Record> = ["2026-12-25T23:00:00Z", "2026-12-26T02:00:00+08:00", "2027-01-02T09:00:00Z", "soon", ""]
            .iter()
            .map(|at| Record {
                id: 0,
                document_id: String::new(),
                table_id: 0,
                row_key: String::new(),
                order: 0,
                values: Map::from_iter([("at".to_owned(), json!(at))]),
                created_at: 0,
                updated_at: 0,
            })
            .collect();
        let series = |kind: &str| answer(&json!({ "kind": kind, "query": { "aggregation": "count", "groupByFieldName": "at" } }), &fields, &records);
        let points = |points: &[(&str, f64)]| Answer::Series(points.iter().map(|(label, count)| ((*label).to_owned(), *count)).collect());
        assert_eq!(series("line"), points(&[("25/12/2026", 2.0), ("02/01/2027", 1.0), ("Empty", 1.0), ("soon", 1.0)]));
        assert_eq!(series("bar"), points(&[("25/12/2026", 2.0), ("02/01/2027", 1.0), ("Empty", 1.0), ("soon", 1.0)]));
    }
}
