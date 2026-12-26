//! The editor's arrangement through the engine (`gridOpen`, `gridSync`, `gridStats`): the axis
//! follows the editor's settings, every kind of change to the document, and the agent's `read`.

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_table_arrange::{Axis, Hits};
use serde_json::{Value, json};

use crate::TableDocument;

struct Table {
    doc: TableDocument,
    table: i64,
    view: i64,
    title: String,
    score: String,
}

/// A table with records "b" (score 2), "a" (score 3), "c" (score 1), in that order.
fn table() -> Table {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    let document = doc.call("file.get", &Value::Null).unwrap()["result"].clone();
    let table = document["tables"][0]["id"].as_i64().unwrap();
    let view = document["tables"][0]["views"][0]["id"].as_i64().unwrap();
    let title = document["tables"][0]["fields"].as_array().unwrap().iter().find(|field| field["isPrimary"] == json!(true)).unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let score = doc.call("field.add", &json!({ "tableId": table, "title": "Score", "kind": "number" })).unwrap()["result"]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    for (name, value) in [("b", 2), ("a", 3), ("c", 1)] {
        doc.call("record.add", &json!({ "tableId": table, "values": { title.clone(): name, score.clone(): value } })).unwrap();
    }
    Table { doc, table, view, title, score }
}

impl Table {
    fn titles(&self, axis: &Axis) -> Vec<String> {
        let records = self.doc.file().list_records(self.table).unwrap();
        axis.ids
            .iter()
            .map(|id| records.iter().find(|record| record.id == *id).unwrap().values[&self.title].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn open(&mut self, params: Value) -> Axis {
        let mut params = params;
        params["tableId"] = json!(self.table);
        params["viewId"] = json!(self.view);
        Axis::decode(&self.doc.grid_open(&params).unwrap()).unwrap()
    }

    /// The hits of `count` rows of `axis` from `from`, in the title and the score.
    fn hits(&mut self, axis: &Axis, from: u32, count: u32) -> Hits {
        let fields = self.doc.call("file.get", &Value::Null).unwrap()["result"]["tables"][0]["fields"].clone();
        let id = |name: &str| fields.as_array().unwrap().iter().find(|field| field["name"] == json!(name)).unwrap()["id"].clone();
        let params = json!({ "epoch": axis.epoch, "from": from, "count": count, "fieldIds": [id(&self.title), id(&self.score)] });
        Hits::decode(&self.doc.grid_hits(&params).unwrap()).unwrap()
    }

    fn sync(&mut self) -> Option<Axis> {
        let bytes = self.doc.grid_sync().unwrap();
        (!bytes.is_empty()).then(|| Axis::decode(&bytes).unwrap())
    }

    /// The titles of the axis a sync answers (it must answer one).
    fn synced(&mut self) -> Vec<String> {
        let axis = self.sync().expect("a new axis");
        self.titles(&axis)
    }

    fn record_id(&self, title: &str) -> i64 {
        self.doc.file().list_records(self.table).unwrap().iter().find(|record| record.values[&self.title] == json!(title)).unwrap().id
    }

    fn sorted_by_title(&self) -> Value {
        json!({ "config": { "sorts": [{ "id": "s", "fieldName": self.title, "direction": "ascending" }] } })
    }
}

#[test]
fn the_axis_follows_the_editor_s_settings_before_they_are_saved() {
    let mut t = table();
    let plain = t.open(json!({}));
    assert_eq!(t.titles(&plain), ["b", "a", "c"]);
    assert_eq!(plain.total, 3);
    let sorted = t.open(t.sorted_by_title());
    assert_eq!(t.titles(&sorted), ["a", "b", "c"]);
    assert!(sorted.epoch > plain.epoch);
    let filtered = t.open(json!({ "config": { "filterTree": { "id": "g", "kind": "group", "conjunction": "and", "children": [
        { "id": "c", "kind": "condition", "fieldName": t.score, "operator": "isGreater", "value": 1 },
    ] } } }));
    assert_eq!(t.titles(&filtered), ["b", "a"]);
    let searched = t.open(json!({ "query": "A" }));
    assert_eq!(t.titles(&searched), ["a"]);
    // The one cell holding it, asked for apart (`gridHits`): the title of the one record.
    let hits = t.hits(&searched, 0, 10);
    assert_eq!((hits.count, hits.holds(0, 0), hits.holds(0, 1)), (1, true, false));
}

#[test]
fn grid_hits_answer_the_cells_holding_the_search_in_a_run_of_rows_as_they_are_now() {
    let mut t = table();
    // "2" is only b's score.
    let axis = t.open(json!({ "query": "2" }));
    assert_eq!(t.titles(&axis), ["b"]);
    let hits = t.hits(&axis, 0, 10);
    assert_eq!((hits.epoch, hits.from, hits.count, hits.fields), (axis.epoch, 0, 1, 2));
    assert_eq!((hits.holds(0, 0), hits.holds(0, 1)), (false, true));
    // An edit that keeps the record where it is leaves the axis; its hits follow the edit.
    let b = t.record_id("b");
    t.doc.call("record.set", &json!({ "tableId": t.table, "recordId": b, "values": { t.title.clone(): "b2" } })).unwrap();
    assert_eq!(t.sync(), None);
    let hits = t.hits(&axis, 0, 10);
    assert_eq!((hits.holds(0, 0), hits.holds(0, 1)), (true, true));
    // Rows past the last: none.
    assert_eq!(t.hits(&axis, 5, 10).count, 0);
    // Without a search no cell holds it.
    let plain = t.open(json!({}));
    let hits = t.hits(&plain, 0, 10);
    assert_eq!(hits.count, 3);
    assert!((0..3).all(|row| !hits.holds(row, 0) && !hits.holds(row, 1)));
    // An axis that is not the latest is refused.
    let error = t.doc.grid_hits(&json!({ "epoch": axis.epoch, "from": 0, "count": 1, "fieldIds": [] })).unwrap_err();
    assert!(error.contains("stale"), "{error}");
    assert!(t.doc.grid_hits(&json!({ "epoch": plain.epoch, "from": 0, "count": 1 })).is_err());
}

/// The editor's footer sums number fields over the shown records without reading them on the
/// page (`gridSummary`, case table.editor.grid/editor).
#[test]
fn the_summary_counts_and_sums_the_numbers_of_the_shown_records() {
    let mut t = table();
    assert!(t.doc.grid_summary(&json!({ "fields": [t.score.clone()] })).is_err(), "no arrangement yet");
    t.open(json!({}));
    let summary = t.doc.grid_summary(&json!({ "fields": [t.score.clone(), t.title.clone()] })).unwrap();
    assert_eq!(summary, json!([{ "field": t.score, "count": 3, "sum": 6.0 }, { "field": t.title, "count": 0, "sum": 0.0 }]));
    // Only the records the arrangement shows; a cell without a number counts for nothing.
    t.open(json!({ "query": "a" }));
    let summary = t.doc.grid_summary(&json!({ "fields": [t.score.clone()] })).unwrap();
    assert_eq!(summary, json!([{ "field": t.score, "count": 1, "sum": 3.0 }]));
    let a = t.record_id("a");
    t.doc.call("record.set", &json!({ "tableId": t.table, "recordId": a, "values": { t.score.clone(): null } })).unwrap();
    let summary = t.doc.grid_summary(&json!({ "fields": [t.score.clone()] })).unwrap();
    assert_eq!(summary, json!([{ "field": t.score, "count": 0, "sum": 0.0 }]));
    assert!(t.doc.grid_summary(&json!({})).is_err(), "fields are named");
}

#[test]
fn a_sync_moves_an_edited_record_and_answers_nothing_when_the_axis_stays() {
    let mut t = table();
    let params = t.sorted_by_title();
    t.open(params);
    assert_eq!(t.sync(), None);
    // A read changes nothing.
    t.doc.call("record.list", &json!({ "tableId": t.table })).unwrap();
    assert_eq!(t.sync(), None);
    let a = t.record_id("a");
    t.doc.call("record.set", &json!({ "tableId": t.table, "recordId": a, "values": { t.title.clone(): "d" } })).unwrap();
    let moved = t.sync().unwrap();
    assert_eq!(t.titles(&moved), ["b", "c", "d"]);
    // An edit that keeps the order keeps the axis.
    let c = t.record_id("c");
    t.doc.call("record.set", &json!({ "tableId": t.table, "recordId": c, "values": { t.score.clone(): 9 } })).unwrap();
    assert_eq!(t.sync(), None);
    // Undo puts it back.
    t.doc.call("history.undo", &json!({})).unwrap();
    t.doc.call("history.undo", &json!({})).unwrap();
    assert_eq!(t.synced(), ["a", "b", "c"]);
    let stats = t.doc.grid_stats();
    assert_eq!(stats["arrange"]["count"], json!(1));
    assert!(stats["relocate"]["count"].as_u64().unwrap() >= 2, "{stats}");
}

#[test]
fn created_and_deleted_records_come_and_go() {
    let mut t = table();
    let params = t.sorted_by_title();
    t.open(params);
    t.doc.call("record.add", &json!({ "tableId": t.table, "values": { t.title.clone(): "aa" } })).unwrap();
    assert_eq!(t.synced(), ["a", "aa", "b", "c"]);
    let b = t.record_id("b");
    t.doc.call("record.delete", &json!({ "tableId": t.table, "recordId": b })).unwrap();
    let axis = t.sync().unwrap();
    assert_eq!(t.titles(&axis), ["a", "aa", "c"]);
    assert_eq!(axis.total, 3);
}

#[test]
fn the_view_s_engine_sorts_and_a_changed_schema_arrange_again() {
    let mut t = table();
    t.open(json!({ "config": {} }));
    let score_id = t.doc.file().get_table(t.table).unwrap().fields.iter().find(|field| field.name == t.score).unwrap().id;
    t.doc
        .call("tableView.setSorts", &json!({ "tableId": t.table, "viewId": t.view, "items": [{ "fieldId": score_id, "direction": "ascending" }] }))
        .unwrap();
    assert_eq!(t.synced(), ["c", "b", "a"]);
    // A field the order reads, deleted: the order falls back to the table's.
    let field = t.doc.file().get_table(t.table).unwrap().fields.iter().find(|field| field.name == t.score).unwrap().id;
    t.doc.call("field.delete", &json!({ "tableId": t.table, "fieldId": field })).unwrap();
    assert_eq!(t.synced(), ["b", "a", "c"]);
}

#[test]
fn changes_imported_from_another_kdm_state_are_arranged() {
    let mut t = table();
    // Another KDM state of the document on its line of changes (the KDM takes changes in order).
    let mut peer = TableDocument::open_with_kdm_state("Tasks.ktable", &[], &t.doc.snapshot().unwrap(), &[]).unwrap();
    let params = t.sorted_by_title();
    t.open(params);
    let since = t.doc.version();
    // The peer's projection numbers its rows itself: the record by its title there.
    let table = peer.call("file.get", &Value::Null).unwrap()["result"]["tables"][0]["id"].as_i64().unwrap();
    let items = peer.call("record.list", &json!({ "tableId": table })).unwrap()["result"]["items"].clone();
    let a = items.as_array().unwrap().iter().find(|record| record["values"][&t.title] == "a").unwrap()["id"].as_i64().unwrap();
    peer.call("record.set", &json!({ "tableId": table, "recordId": a, "values": { t.title.clone(): "z" } })).unwrap();
    let changes = peer.export_changes(&since).unwrap();
    t.doc.import_changes(&changes).unwrap();
    assert_eq!(t.synced(), ["b", "c", "z"]);
}

#[test]
fn collapsed_groups_are_marked_without_arranging_again() {
    let mut t = table();
    let config = json!({ "config": { "groups": [{ "id": "g", "fieldName": t.score, "direction": "descending" }] } });
    let open = t.open(config.clone());
    assert_eq!(t.titles(&open), ["a", "b", "c"]);
    assert_eq!(open.groups.iter().map(|group| group.id.as_str()).collect::<Vec<_>>(), ["g0:3", "g0:2", "g0:1"]);
    let mut collapsed = config;
    collapsed["collapsed"] = json!(["g0:2"]);
    let axis = t.open(collapsed);
    assert_eq!(axis.groups.iter().map(|group| group.collapsed).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(t.doc.grid_stats()["arrange"]["count"], json!(1));
}

/// A filter by day finds a time on the day the page shows it, in the page's time zone; where no
/// person looks (the agent's `read`, the picture) the filter's days are UTC's
/// (case regressions/issue-date-filter-day).
#[test]
fn a_filter_by_day_finds_a_time_on_the_day_the_page_shows_it() {
    let mut t = table();
    let at = t.doc.call("field.add", &json!({ "tableId": t.table, "title": "At", "kind": "datetime" })).unwrap()["result"].clone();
    let (at_id, at) = (at["id"].as_i64().unwrap(), at["name"].as_str().unwrap().to_owned());
    // In Shanghai 14 June 02:30, and 13 June 12:00.
    let add = |t: &mut Table, title: &str, time: &str| {
        t.doc.call("record.add", &json!({ "tableId": t.table, "values": { t.title.clone(): title, at.clone(): time } })).unwrap();
    };
    add(&mut t, "night", "2026-06-13T18:30:00Z");
    add(&mut t, "noon", "2026-06-13T04:00:00Z");
    let shanghai = json!([[-8.64e15, 480]]);
    let on = |t: &mut Table, day: &str, zone: Value| {
        let condition = json!({ "id": "c", "kind": "condition", "fieldName": at, "operator": "is", "value": day });
        let axis = t
            .open(json!({ "config": { "filterTree": { "id": "g", "kind": "group", "conjunction": "and", "children": [condition] } }, "zone": zone }));
        t.titles(&axis)
    };
    assert_eq!(on(&mut t, "2026-06-13", Value::Null), ["night", "noon"]);
    assert_eq!(on(&mut t, "2026-06-13", shanghai.clone()), ["noon"]);
    assert_eq!(on(&mut t, "2026-06-14", shanghai.clone()), ["night"]);
    // A record written after takes its place by the same days.
    add(&mut t, "later", "2026-06-13T20:00:00Z");
    assert_eq!(t.synced(), ["night", "later"]);
    // Every record the filter keeps shows the day it asks for.
    let zone = kition_time::Zone { changes: vec![(i64::MIN, 480)] };
    let field = t.doc.file().get_table(t.table).unwrap().fields.into_iter().find(|field| field.id == at_id).unwrap();
    for record in t.doc.file().list_records(t.table).unwrap() {
        let shown = kition_table_grid::format::date_in(&field, record.values.get(&at), &zone);
        let title = record.values[&t.title].as_str().unwrap().to_owned();
        assert_eq!(shown.starts_with("2026/06/14"), ["night", "later"].contains(&title.as_str()), "{title}: {shown}");
    }
    assert!(t.doc.grid_open(&json!({ "tableId": t.table, "viewId": t.view, "zone": [[0, "east"]] })).unwrap_err().contains("zone"));

    let tree = json!({ "conjunction": "and", "children": [{ "condition": { "fieldId": at_id, "operator": "is", "value": "2026-06-13" } }] });
    t.doc.call("tableView.setFilterTree", &json!({ "tableId": t.table, "viewId": t.view, "tree": tree })).unwrap();
    let read = t.doc.call("file.read", &json!({ "viewId": t.view })).unwrap()["result"].clone();
    assert_eq!(read["total"], json!(3), "a read filters by the days of UTC: {read}");
}

/// The editor's search finds a time by the text its cell shows, in the page's time zone and the
/// field's format, and marks that cell; what the file stores of it finds nothing (case
/// regressions/issue-search-shown-date).
#[test]
fn a_search_finds_a_date_as_its_cell_shows_it() {
    let mut t = table();
    let mut add = |title: &str, format: &str| {
        let params = json!({ "tableId": t.table, "title": title, "kind": "datetime", "options": { "dateFormat": format } });
        let added = t.doc.call("field.add", &params).unwrap()["result"].clone();
        (added["id"].as_i64().unwrap(), added["name"].as_str().unwrap().to_owned())
    };
    let (dashed, slashed) = (add("At", "yearMonthDayTimeDash"), add("Day", "dayMonthYearSlash"));
    // In Shanghai 26 December 07:00, and 25 December 12:00.
    for (title, time) in [("night", "2026-12-25T23:00:00Z"), ("noon", "2026-12-25T04:00:00Z")] {
        let values = json!({ t.title.clone(): title, dashed.1.clone(): time, slashed.1.clone(): time });
        t.doc.call("record.add", &json!({ "tableId": t.table, "values": values })).unwrap();
    }
    let shanghai = json!([[-8.64e15, 480]]);
    let mut found = |query: &str, zone: &Value| {
        let axis = t.open(json!({ "query": query, "zone": zone }));
        let params = json!({ "epoch": axis.epoch, "from": 0, "count": 10, "fieldIds": [dashed.0, slashed.0] });
        let hits = Hits::decode(&t.doc.grid_hits(&params).unwrap()).unwrap();
        t.titles(&axis).into_iter().enumerate().map(|(row, title)| (title, hits.holds(row, 0), hits.holds(row, 1))).collect::<Vec<_>>()
    };
    let one = |title: &str, dashed: bool, slashed: bool| vec![(title.to_owned(), dashed, slashed)];
    assert_eq!(found("2026-12-26", &shanghai), one("night", true, false));
    assert_eq!(found("26/12/2026", &shanghai), one("night", false, true));
    assert_eq!(found("2026-12-25", &shanghai), one("noon", true, false));
    assert!(found("23:00", &shanghai).is_empty());
    // Without a zone the grid shows UTC, and so is the search.
    assert_eq!(found("23:00", &Value::Null), one("night", true, false));
    assert!(found("2026-12-26", &Value::Null).is_empty());
}

/// What the agent's guide says of a time in a read: the filter's day is the time's day in UTC, and
/// the answer holds the time as it is stored, its own offset included (case
/// regressions/issue-date-filter-day).
#[test]
fn a_read_filters_by_the_day_in_utc_and_answers_a_time_as_it_is_stored() {
    let mut t = table();
    let at = t.doc.call("field.add", &json!({ "tableId": t.table, "title": "At", "kind": "datetime" })).unwrap()["result"].clone();
    let stored = "2026-06-14T02:30:00+08:00";
    let values = json!({ t.title.clone(): "night", at["name"].as_str().unwrap(): stored });
    t.doc.call("record.add", &json!({ "tableId": t.table, "values": values })).unwrap();
    for (day, total) in [("2026-06-13", 1), ("2026-06-14", 0)] {
        let tree = json!({ "conjunction": "and", "children": [{ "condition": { "fieldId": at["id"], "operator": "is", "value": day } }] });
        t.doc.call("tableView.setFilterTree", &json!({ "tableId": t.table, "viewId": t.view, "tree": tree })).unwrap();
        let read = t.doc.call("file.read", &json!({ "viewId": t.view })).unwrap()["result"].clone();
        assert_eq!(read["total"], json!(total), "{day}: {read}");
        assert_eq!(read["rows"].to_string().contains(stored), total == 1, "{day}: {read}");
    }
}

/// The check, the filter and the grid read the same values as dates (`date_forms.json`): the grid
/// shows any other as it is stored, the filter finds no day in it, and the check reports it, without
/// a fix, which could only clear it (case regressions/issue-check-date-forms).
#[test]
fn the_check_the_filter_and_the_grid_read_the_same_values_as_dates() {
    let forms: Vec<Value> = serde_json::from_str(include_str!("../../../crates/engine/file/tests/date_forms.json")).unwrap();
    let mut t = table();
    let at = t.doc.call("field.add", &json!({ "tableId": t.table, "title": "At", "kind": "datetime" })).unwrap()["result"].clone();
    let (at_id, at) = (at["id"].as_i64().unwrap(), at["name"].as_str().unwrap().to_owned());
    for (number, form) in forms.iter().enumerate() {
        let values = json!({ t.title.clone(): format!("form {number}"), at.clone(): form["value"] });
        t.doc.call("record.add", &json!({ "tableId": t.table, "values": values })).unwrap();
    }
    let condition = json!({ "id": "c", "kind": "condition", "fieldName": at, "operator": "isNotEmpty" });
    let axis = t.open(json!({ "config": { "filterTree": { "id": "g", "kind": "group", "conjunction": "and", "children": [condition] } } }));
    let filtered = t.titles(&axis);
    let found = t.doc.check();
    let field = t.doc.file().get_table(t.table).unwrap().fields.into_iter().find(|field| field.id == at_id).unwrap();
    let records = t.doc.file().list_records(t.table).unwrap();
    for (number, form) in forms.iter().enumerate() {
        let is_date = form["instant"].is_number() || form["written"].is_number();
        let title = format!("form {number}");
        let record = records.iter().find(|record| record.values[&t.title] == json!(title)).unwrap();
        let shown = kition_table_grid::format::date(&field, Some(&form["value"]));
        let day = form["day"].as_str().unwrap_or("2026/06/13");
        assert_eq!(shown.starts_with(&format!("{day} ")), is_date, "the grid shows {form} as {shown}");
        assert_eq!(filtered.contains(&title), is_date, "the filter reads {form}");
        let id = json!(crate::agent_ids::typed(crate::agent_ids::Kind::Record, &record.row_key));
        let reported = found.iter().find(|found| serde_json::to_value(&found.target).unwrap()["objectId"] == id);
        assert_eq!(reported.is_none(), is_date, "the check reads {form}: {reported:?}");
        assert!(reported.is_none_or(|found| found.code == "table.field-type-mismatch" && found.fix.is_none()), "{form}: {reported:?}");
    }
}

/// A date column written with slashes and without its zeros imports as dates: the grid shows them, a
/// filter by day finds them and the check has nothing to report. A column whose day and month cannot
/// be told apart stays text (case regressions/issue-import-dates-as-stored).
#[test]
fn an_imported_date_is_shown_filtered_and_checked_as_a_date() {
    let mut t = table();
    let content = "Title,Day,At,Either\nfirst,2024/1/3,2024/1/3 9:05,3/4/2024\nsecond,2024/11/30,2024/11/30 18:30:15,5/6/2024\n";
    let params = json!({
        "fileName": "days.csv", "content": base64::engine::general_purpose::STANDARD.encode(content),
        "target": { "kind": "existingTable", "tableId": t.table }, "writeMode": "append", "schemaMode": "preserve",
    });
    t.doc.call("file.runImport", &params).unwrap();
    let fields = t.doc.file().get_table(t.table).unwrap().fields;
    let field = |title: &str| fields.iter().find(|field| field.title == title).unwrap().clone();
    let (day, at, either) = (field("Day"), field("At"), field("Either"));
    assert_eq!([&day, &at, &either].map(|field| field.field_type.as_str()), ["date", "datetime", "text"]);
    let records = t.doc.file().list_records(t.table).unwrap();
    let row = records.iter().find(|record| record.values.get(&t.title) == Some(&json!("first"))).unwrap();
    assert_eq!(row.values[&day.name], json!("2024-01-03"));
    assert_eq!(row.values[&at.name], json!("2024-01-03T09:05:00"));
    assert_eq!(row.values[&either.name], json!("3/4/2024"));
    assert_eq!(kition_table_grid::format::date(&day, row.values.get(&day.name)), "2024/01/03");
    assert_eq!(kition_table_grid::format::date(&at, row.values.get(&at.name)), "2024/01/03 09:05");
    assert!(t.doc.check().is_empty(), "{:?}", t.doc.check());
    for field in [&day, &at] {
        let tree = json!({ "conjunction": "and", "children": [{ "condition": { "fieldId": field.id, "operator": "is", "value": "2024-01-03" } }] });
        t.doc.call("tableView.setFilterTree", &json!({ "tableId": t.table, "viewId": t.view, "tree": tree })).unwrap();
        let read = t.doc.call("file.read", &json!({ "viewId": t.view })).unwrap()["result"].clone();
        assert_eq!(read["total"], json!(1), "{}: {read}", field.title);
    }
}

/// An import is written in several transactions (its new records 500 at a time, what `replace`
/// deletes before them). A grid open on the table takes in all of them, then all of its undo and of
/// its redo, and the request answers all it changed (case regressions/issue-import-open-grid).
#[test]
fn an_open_grid_takes_in_a_whole_import_its_undo_and_its_redo() {
    let rows: Vec<String> = (0..501).map(|row| format!("row {row}")).collect();
    let content = base64::engine::general_purpose::STANDARD.encode(format!("Title,Score\n{}\n", rows.join(",1\n") + ",1"));
    for (mode, kept, deleted) in [("append", vec!["b", "a", "c"], 0), ("replace", Vec::new(), 3)] {
        let mut t = table();
        let axis = t.open(json!({}));
        assert_eq!(t.titles(&axis), ["b", "a", "c"]);
        let params = json!({
            "fileName": "rows.csv", "content": content, "target": { "kind": "existingTable", "tableId": t.table },
            "writeMode": mode, "schemaMode": "preserve",
        });
        let change = t.doc.call("file.runImport", &params).unwrap()["change"].clone();
        let count = |list: &str| change[list].as_array().unwrap().len();
        assert_eq!((count("recordsUpserted"), count("recordsDeleted")), (501, deleted), "{mode}");
        let imported: Vec<String> = kept.iter().map(|title| (*title).to_owned()).chain(rows.iter().cloned()).collect();
        assert_eq!(t.synced(), imported, "{mode}");
        t.doc.call("history.undo", &json!({})).unwrap();
        assert_eq!(t.synced(), ["b", "a", "c"], "{mode}, undone");
        t.doc.call("history.redo", &json!({})).unwrap();
        assert_eq!(t.synced(), imported, "{mode}, redone");
    }
}

#[test]
fn a_sync_before_an_open_and_a_missing_view_are_errors() {
    let mut t = table();
    assert!(t.doc.grid_sync().unwrap_err().contains("gridOpen"));
    assert!(t.doc.grid_open(&json!({ "tableId": t.table, "viewId": 999_999 })).unwrap_err().contains("not found"));
    assert!(t.doc.grid_open(&json!({ "viewId": t.view })).unwrap_err().contains("tableId"));
}

#[test]
fn the_agent_reads_a_view_in_the_editor_s_order() {
    let mut t = table();
    let score_id = t.doc.file().get_table(t.table).unwrap().fields.iter().find(|field| field.name == t.score).unwrap().id;
    t.doc
        .call("tableView.setSorts", &json!({ "tableId": t.table, "viewId": t.view, "items": [{ "fieldId": score_id, "direction": "descending" }] }))
        .unwrap();
    let axis = t.open(json!({}));
    let read = t.doc.call("file.read", &json!({ "viewId": t.view })).unwrap()["result"].clone();
    let rows = read["rows"].as_array().or_else(|| read["records"].as_array()).unwrap();
    let ids: Vec<i64> = rows.iter().map(|row| row["id"].as_i64().or_else(|| row["recordId"].as_i64()).unwrap()).collect();
    assert_eq!(ids, axis.ids);
    assert_eq!(t.titles(&axis), ["a", "b", "c"]);
}
