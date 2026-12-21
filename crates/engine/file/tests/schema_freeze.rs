//! The document shapes frozen for the release (schema version 1): what is edited per item or per
//! character is a container. Each test edits two copies of one document on one line of changes,
//! one after the other, sends each one's changes to the other, and checks that both edits are
//! there and that both copies read the same (the KDM takes changes in order; concurrent edits are
//! not merged since kition-sdk's plain document model):
//!
//! - a select's options are `Choice` objects its `Field.choices` lists, and its cells hold choice
//!   ids (options added on both sides are both kept; a renamed option renames the cell another
//!   copy set meanwhile);
//! - a long text's characters are a `CellText`'s `text` (typing in two places of one cell);
//! - a field's AI prompt is its `aiPrompt` text;
//! - a view config names fields by object id, and never stores the editor's search.

use kition_kdm::{ObjectId, Origin};
use kition_table_file::kdm::model::{CELL_TEXT, CHOICE};
use kition_table_file::{CreateOptions, FieldPatch, FieldSpec, TableFile, TableSpec, ViewPatch};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

/// A new handle (its own KDM state actor, no undo history) on the document `changes` holds.
fn join(changes: &[u8]) -> TableFile {
    let mut file = ok(TableFile::create_from_kdm_state_in_memory(changes));
    file.set_origin(Origin::person("user:test"));
    file
}

/// One document in two copies, each held by its own handle: a table "Tasks" (Title; Status, a
/// select of To do and Done; Notes, a long text; Summary, an AI field with a prompt) and one
/// record. Answers both handles and the table, record and field ids, which the copies share.
struct Copies {
    here: TableFile,
    there: TableFile,
    table: i64,
    record: i64,
    status: i64,
    summary: i64,
}

fn copies() -> Copies {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "Shared".into(), ..CreateOptions::default() }));
    file.set_origin(Origin::person("user:test"));
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![
            FieldSpec { primary: true, ..field("Title", "text") },
            FieldSpec { options: json!({ "choices": ["To do", "Done"] }), ..field("Status", "singleSelect") },
            field("Notes", "longText"),
            FieldSpec { options: json!({ "aiConfig": { "kind": "customize" } }), ai_prompt: "Summarize notes".into(), ..field("Summary", "ai") },
        ],
        ..TableSpec::default()
    }));
    let record = ok(file.create_record(table.id, &values(json!({ "title": "Write", "status": "To do", "notes": "hello world" }))));
    let id = |name: &str| table.fields.iter().find(|field| field.name == name).map(|field| field.id).unwrap_or_else(|| panic!("{name}"));
    let (status, summary) = (id("status"), id("summary"));
    let everything = ok(file.export_kdm_state_changes(&kition_kdm::Version::empty()));
    Copies { here: join(&everything), there: join(&everything), table: table.id, record: record.id, status, summary }
}

impl Copies {
    /// Sends each copy's changes to the other, as the relay does.
    fn exchange(&mut self) {
        let to_there = ok(self.here.export_kdm_state_changes(&self.there.kdm_state_version()));
        let to_here = ok(self.there.export_kdm_state_changes(&self.here.kdm_state_version()));
        ok(self.there.import_kdm_state_changes(&to_there));
        ok(self.here.import_kdm_state_changes(&to_here));
    }

    /// What both copies read of the record and of a field: equal on both sides.
    fn converged(&self, field_id: i64) -> (Map<String, Value>, Map<String, Value>, String) {
        let read = |file: &TableFile| {
            let record = ok(file.get_record(self.table, self.record));
            let field = ok(file.get_field(self.table, field_id));
            (record.values, field.options, field.ai_prompt)
        };
        let (here, there) = (read(&self.here), read(&self.there));
        assert_eq!(here, there, "both copies read the same");
        assert_eq!(self.here.kdm_state().version(), self.there.kdm_state().version(), "both KDM states hold the same changes");
        here
    }
}

fn choices(options: &Map<String, Value>) -> Vec<String> {
    options.get("choices").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

#[test]
fn options_added_on_both_sides_are_both_kept() {
    let mut c = copies();
    let patch = |choices: Value| FieldPatch { options: Some(json!({ "choices": choices })), ..FieldPatch::default() };
    ok(c.here.update_field(c.table, c.status, &patch(json!(["To do", "Done", "Blocked"]))));
    c.exchange();
    ok(c.there.update_field(c.table, c.status, &patch(json!(["To do", "Done", "Blocked", "Later"]))));
    c.exchange();
    let (_, options, _) = c.converged(c.status);
    let mut merged = choices(&options);
    assert_eq!(merged.get(..2), Some(&["To do".to_owned(), "Done".to_owned()][..]), "{merged:?}");
    merged.sort();
    assert_eq!(merged, vec!["Blocked", "Done", "Later", "To do"]);
    // The options are objects of the document, listed by the field.
    let field = ok(c
        .here
        .kdm_state()
        .objects_of_type("Field")
        .into_iter()
        .find(|id| c.here.kdm_state().get(id, "name").ok().and_then(|name| name.as_str().map(str::to_owned)).as_deref() == Some("status"))
        .ok_or("no status field"));
    assert_eq!(ok(c.here.kdm_state().list(&field, "choices")).len(), 4);
    assert!(c.here.kdm_state().get(&field, "options").unwrap_or(Value::Null).get("choices").is_none(), "no choices left in the options json");
}

#[test]
fn an_option_renamed_on_one_side_renames_the_cell_set_on_the_other() {
    let mut c = copies();
    ok(c.there.update_record(c.table, c.record, &values(json!({ "status": "Done" })), None));
    c.exchange();
    ok(c.here.update_field(c.table, c.status, &FieldPatch { options: Some(json!({ "choices": ["To do", "Finished"] })), ..FieldPatch::default() }));
    c.exchange();
    let (record, options, _) = c.converged(c.status);
    assert_eq!(choices(&options), vec!["To do", "Finished"]);
    assert_eq!(record.get("status"), Some(&json!("Finished")), "the cell holds the option, not its name");
    // The cell stores the choice's id.
    let row_key = ok(c.here.get_record(c.table, c.record)).row_key;
    let stored = ok(c.here.kdm_state().map_get(&ObjectId::from_string(row_key), "values", &status_object(&c.here)));
    let choice = ObjectId::from_string(stored.as_str().unwrap_or_default());
    assert_eq!(ok(c.here.kdm_state().object_type(&choice)), CHOICE);
}

fn status_object(file: &TableFile) -> String {
    file.kdm_state()
        .objects_of_type("Field")
        .into_iter()
        .find(|id| file.kdm_state().get(id, "name").ok().and_then(|name| name.as_str().map(str::to_owned)).as_deref() == Some("status"))
        .map(|id| id.to_string())
        .unwrap_or_else(|| panic!("no status field"))
}

#[test]
fn a_value_that_names_no_option_stays_a_value_the_field_does_not_list() {
    let mut c = copies();
    ok(c.here.update_record(c.table, c.record, &values(json!({ "status": "Blocked" })), None));
    let record = ok(c.here.get_record(c.table, c.record));
    assert_eq!(record.values.get("status"), Some(&json!("Blocked")));
    let field = ok(c.here.get_field(c.table, c.status));
    assert_eq!(choices(&field.options), vec!["To do", "Done"], "the field does not list it");
    // Listing it makes it one of the options: the same choice, so the cell keeps it.
    ok(c.here.update_field(
        c.table,
        c.status,
        &FieldPatch { options: Some(json!({ "choices": ["To do", "Done", "Blocked"] })), ..FieldPatch::default() },
    ));
    ok(c.here.update_field(
        c.table,
        c.status,
        &FieldPatch { options: Some(json!({ "choices": ["To do", "Done", "On hold"] })), ..FieldPatch::default() },
    ));
    assert_eq!(ok(c.here.get_record(c.table, c.record)).values.get("status"), Some(&json!("On hold")), "renamed in place");
}

#[test]
fn typing_in_two_places_of_one_long_text_keeps_both() {
    let mut c = copies();
    ok(c.here.update_record(c.table, c.record, &values(json!({ "notes": "hello brave world" })), None));
    c.exchange();
    ok(c.there.update_record(c.table, c.record, &values(json!({ "notes": "hello brave world!" })), None));
    c.exchange();
    let (record, _, _) = c.converged(c.status);
    assert_eq!(record.get("notes"), Some(&json!("hello brave world!")));
    // The characters are a CellText's text; the cell holds its id.
    let row_key = ok(c.here.get_record(c.table, c.record)).row_key;
    let notes = c
        .here
        .kdm_state()
        .objects_of_type("Field")
        .into_iter()
        .find(|id| c.here.kdm_state().get(id, "name").ok().and_then(|name| name.as_str().map(str::to_owned)).as_deref() == Some("notes"))
        .unwrap_or_else(|| panic!("no notes field"));
    let stored = ok(c.here.kdm_state().map_get(&ObjectId::from_string(row_key), "values", notes.as_str()));
    let text = ObjectId::from_string(stored.as_str().unwrap_or_default());
    assert_eq!(ok(c.here.kdm_state().object_type(&text)), CELL_TEXT);
    assert_eq!(ok(c.here.kdm_state().text(&text, "text")), "hello brave world!");
}

#[test]
fn a_long_text_changes_type_and_back() {
    let mut c = copies();
    let notes = ok(c.here.list_fields(c.table)).into_iter().find(|field| field.name == "notes").map(|field| field.id).unwrap_or_default();
    ok(c.here.update_field(c.table, notes, &FieldPatch { field_type: Some("text".into()), ..FieldPatch::default() }));
    assert_eq!(ok(c.here.get_record(c.table, c.record)).values.get("notes"), Some(&json!("hello world")));
    assert!(c.here.kdm_state().objects_of_type(CELL_TEXT).is_empty(), "a text cell holds its value");
    ok(c.here.update_field(c.table, notes, &FieldPatch { field_type: Some("longText".into()), ..FieldPatch::default() }));
    assert_eq!(ok(c.here.get_record(c.table, c.record)).values.get("notes"), Some(&json!("hello world")));
    assert_eq!(c.here.kdm_state().objects_of_type(CELL_TEXT).len(), 1);
    // Clearing the cell drops its text.
    ok(c.here.update_record(c.table, c.record, &values(json!({ "notes": null })), None));
    assert!(c.here.kdm_state().objects_of_type(CELL_TEXT).is_empty());
}

#[test]
fn editing_an_ai_prompt_in_two_places_keeps_both() {
    let mut c = copies();
    let prompt = |text: &str| FieldPatch { ai_prompt: Some(text.into()), ..FieldPatch::default() };
    ok(c.here.update_field(c.table, c.summary, &prompt("Summarize the notes")));
    c.exchange();
    ok(c.there.update_field(c.table, c.summary, &prompt("Summarize the notes briefly")));
    c.exchange();
    let (_, _, ai_prompt) = c.converged(c.summary);
    assert_eq!(ai_prompt, "Summarize the notes briefly");
}

#[test]
fn a_view_config_names_fields_by_id_and_never_stores_the_search() {
    let c = copies();
    let mut here = c.here;
    let view = ok(here.get_table(c.table)).views.first().map(|view| view.id).unwrap_or_default();
    let config = json!({
        "searchQuery": "secret words",
        "sorts": [{ "fieldName": "status", "direction": "descending" }],
        "coverFieldName": "status",
        "hiddenFieldNames": ["notes"],
        "filterTree": { "kind": "group", "conjunction": "and", "children": [
            { "kind": "condition", "fieldName": "title", "operator": "contains", "value": "a" }
        ] },
    });
    let updated = ok(here.update_view(c.table, view, &ViewPatch { config: Some(config), ..ViewPatch::default() }));
    // The projection, which the API and the editor read, names the fields by name.
    assert_eq!(updated.config.get("searchQuery"), None);
    let sorts = updated.config["sorts"].as_array().cloned().unwrap_or_default();
    assert_eq!(sorts.len(), 1, "{sorts:?}");
    assert_eq!((&sorts[0]["fieldName"], &sorts[0]["direction"]), (&json!("status"), &json!("descending")), "{sorts:?}");
    assert_eq!(updated.config["coverFieldName"], json!("status"));
    assert_eq!(updated.config["hiddenFieldNames"], json!(["notes"]));
    assert_eq!(updated.config["filterTree"]["children"][0]["fieldName"], json!("title"));
    // The document names them by object id, and holds no search.
    let object = here.kdm_state().objects_of_type("View").into_iter().next().unwrap_or_else(|| panic!("no view"));
    let register = ok(here.kdm_state().get(&object, "config"));
    let stored = ok(kition_table_file::kdm::view_store::assemble(here.kdm_state(), &object));
    let status = status_object(&here);
    assert_eq!(stored["sorts"], json!([{ "field": status, "direction": "descending" }]));
    assert_eq!(ok(here.kdm_state().list(&object, "sorts")).len(), 1, "the sorts are Sort objects");
    assert!(register.get("sorts").is_none(), "not in the config register: {register}");
    assert_eq!(register["coverField"], json!(status));
    assert!(register.get("searchQuery").is_none() && register.get("coverFieldName").is_none());
    assert!(!String::from_utf8_lossy(&ok(here.kdm_state().snapshot())).contains("secret words"), "the search is in no byte of the KDM state");
    // The API's sorts name the field by its integer id; the document does not.
    let est = ok(here.create_field(c.table, &field("Est", "number"))).id;
    ok(here.replace_view_sorts(view, &[kition_table_file::ViewSort { field_id: est, direction: "ascending".into() }]));
    assert_eq!(ok(here.list_view_sorts(view)), vec![kition_table_file::ViewSort { field_id: est, direction: "ascending".into() }]);
    let stored = ok(kition_table_file::kdm::view_store::assemble(here.kdm_state(), &object));
    assert!(stored["sorts"][0].get("fieldId").is_none() && stored["sorts"][0]["field"].is_string(), "{stored}");
}

/// The view's config as the editor reads it, with `change` applied to it.
fn edit_view(file: &mut TableFile, table: i64, change: impl FnOnce(&mut Map<String, Value>)) -> Map<String, Value> {
    let view = ok(file.get_table(table)).views.first().cloned().unwrap_or_else(|| panic!("no view"));
    let mut config = view.config.clone();
    change(&mut config);
    ok(file.update_view(table, view.id, &ViewPatch { config: Some(Value::Object(config)), ..ViewPatch::default() })).config
}

fn view_config(file: &TableFile, table: i64) -> Map<String, Value> {
    ok(file.get_table(table)).views.first().map(|view| view.config.clone()).unwrap_or_default()
}

fn condition(id: &str, field: &str, value: &str) -> Value {
    json!({ "id": id, "kind": "condition", "fieldName": field, "operator": "contains", "value": value })
}

#[test]
fn filters_added_on_both_sides_are_both_kept() {
    let mut c = copies();
    let tree = |children: Vec<Value>| json!({ "id": "root", "kind": "group", "conjunction": "and", "children": children });
    edit_view(&mut c.here, c.table, |config| {
        config.insert("filterTree".into(), tree(vec![condition("a", "title", "Write")]));
    });
    let start = ok(c.here.export_kdm_state_changes(&c.there.kdm_state_version()));
    ok(c.there.import_kdm_state_changes(&start));
    edit_view(&mut c.here, c.table, |config| {
        config.insert("filterTree".into(), tree(vec![condition("a", "title", "Write"), condition("b", "title", "Here")]));
    });
    c.exchange();
    edit_view(&mut c.there, c.table, |config| {
        config.insert(
            "filterTree".into(),
            tree(vec![condition("a", "title", "Write"), condition("b", "title", "Here"), condition("c", "notes", "There")]),
        );
    });
    c.exchange();
    let (here, there) = (view_config(&c.here, c.table), view_config(&c.there, c.table));
    assert_eq!(here, there, "both copies read the same");
    let ids: Vec<&str> =
        here["filterTree"]["children"].as_array().unwrap_or_else(|| panic!("{here:?}")).iter().filter_map(|node| node["id"].as_str()).collect();
    assert_eq!(ids.first(), Some(&"a"));
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec!["a", "b", "c"], "{ids:?}");
    // The filters are objects of the document, naming their fields by object id.
    let filters = c.here.kdm_state().objects_of_type("Filter");
    assert_eq!(filters.len(), 4, "the root group and three conditions");
    let view = c.here.kdm_state().objects_of_type("View").into_iter().next().unwrap_or_else(|| panic!("no view"));
    let stored = ok(c.here.kdm_state().get(&view, "config"));
    assert!(stored.get("filterTree").is_none(), "the tree is not in the config register: {stored}");
}

#[test]
fn sorts_reordered_on_one_side_and_added_on_the_other_merge() {
    let mut c = copies();
    let items = |names: &[&str]| {
        json!(names.iter().map(|name| json!({ "id": format!("s-{name}"), "fieldName": name, "direction": "ascending" })).collect::<Vec<_>>())
    };
    edit_view(&mut c.here, c.table, |config| {
        config.insert("sorts".into(), items(&["title", "status"]));
    });
    let start = ok(c.here.export_kdm_state_changes(&c.there.kdm_state_version()));
    ok(c.there.import_kdm_state_changes(&start));
    edit_view(&mut c.here, c.table, |config| {
        config.insert("sorts".into(), items(&["status", "title"]));
    });
    c.exchange();
    edit_view(&mut c.there, c.table, |config| {
        config.insert("sorts".into(), items(&["status", "title", "notes"]));
    });
    c.exchange();
    let (here, there) = (view_config(&c.here, c.table), view_config(&c.there, c.table));
    assert_eq!(here, there);
    let names: Vec<&str> =
        here["sorts"].as_array().unwrap_or_else(|| panic!("{here:?}")).iter().filter_map(|item| item["fieldName"].as_str()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    let at = |name: &str| names.iter().position(|found| *found == name).unwrap_or_else(|| panic!("{name} in {names:?}"));
    assert!(at("status") < at("title"), "the reorder is kept: {names:?}");
    assert_eq!(c.here.kdm_state().objects_of_type("Sort").len(), 3);
}

#[test]
fn columns_hidden_and_placed_on_both_sides_are_all_kept() {
    let mut c = copies();
    edit_view(&mut c.here, c.table, |config| {
        config.insert("hiddenFieldNames".into(), json!(["notes"]));
    });
    c.exchange();
    edit_view(&mut c.there, c.table, |config| {
        config.insert("hiddenFieldNames".into(), json!(["notes", "status"]));
    });
    c.exchange();
    let mut hidden: Vec<String> = view_config(&c.here, c.table)["hiddenFieldNames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    hidden.sort();
    assert_eq!(hidden, vec!["notes", "status"]);
    assert_eq!(view_config(&c.here, c.table), view_config(&c.there, c.table));
    // A column's place is one entry of the view's layout: two columns placed one after the other both keep theirs.
    let view = ok(c.here.get_table(c.table)).views[0].id;
    let fields = ok(c.here.list_fields(c.table));
    let (first, second) = (fields[1].id, fields[2].id);
    ok(c.here.upsert_view_field(view, first, &kition_table_file::ViewFieldPatch { position: Some(5), ..Default::default() }));
    c.exchange();
    ok(c.there.upsert_view_field(view, second, &kition_table_file::ViewFieldPatch { frozen: Some(true), ..Default::default() }));
    c.exchange();
    let layout = view_config(&c.here, c.table)["fieldLayout"].clone();
    assert_eq!(layout.as_object().map(Map::len), Some(2), "{layout}");
    assert_eq!(view_config(&c.here, c.table), view_config(&c.there, c.table));
}

#[test]
fn widgets_added_and_edited_on_both_sides_are_both_kept_and_name_fields_by_id() {
    let mut c = copies();
    let widget =
        |id: &str, title: &str| json!({ "id": id, "title": title, "kind": "bar", "query": { "aggregation": "count", "groupByFieldName": "status" } });
    let dashboard = |widgets: Vec<Value>, layout: Value| -> (Value, Map<String, Value>) {
        let config = json!({ "order": 1, "sourceTable": 0, "layout": layout });
        (config, widgets.into_iter().map(|w| (w["id"].as_str().unwrap_or_default().to_owned(), w)).collect())
    };
    let table = c.table;
    let config_of = |config: Value| -> Value {
        let mut config = config;
        config["sourceTable"] = json!(table);
        config
    };
    let (config, widgets) = dashboard(vec![widget("w1", "By status")], json!([{ "widgetId": "w1", "x": 0, "y": 0, "width": 4, "height": 3 }]));
    ok(c.here.upsert_dashboard(Some("d1"), "Overview", config_of(config), &widgets));
    let start = ok(c.here.export_kdm_state_changes(&c.there.kdm_state_version()));
    ok(c.there.import_kdm_state_changes(&start));
    let (config, widgets) = dashboard(
        vec![widget("w1", "By status"), widget("w2", "Added here")],
        json!([{ "widgetId": "w1", "x": 0, "y": 0, "width": 4, "height": 3 }, { "widgetId": "w2", "x": 4, "y": 0, "width": 4, "height": 3 }]),
    );
    ok(c.here.upsert_dashboard(Some("d1"), "Overview", config_of(config), &widgets));
    c.exchange();
    let (config, widgets) = dashboard(
        vec![widget("w1", "Renamed there"), widget("w2", "Added here")],
        json!([{ "widgetId": "w1", "x": 0, "y": 0, "width": 4, "height": 3 }, { "widgetId": "w2", "x": 4, "y": 0, "width": 4, "height": 3 }]),
    );
    ok(c.there.upsert_dashboard(Some("d1"), "Overview", config_of(config), &widgets));
    c.exchange();
    let (here, there) = (ok(c.here.list_dashboards()), ok(c.there.list_dashboards()));
    assert_eq!(here, there);
    let board = &here[0];
    assert_eq!(board.widgets["w1"]["title"], "Renamed there");
    assert_eq!(board.widgets["w2"]["title"], "Added here");
    assert_eq!(board.widgets["w2"]["query"]["groupByFieldName"], "status", "readers name the field");
    assert_eq!(board.config["layout"].as_array().map(Vec::len), Some(2), "{:?}", board.config);
    // The document names the field by its object id.
    let stored: Vec<Value> = c.here.kdm_state().objects_of_type("Widget").iter().map(|id| ok(c.here.kdm_state().get(id, "query"))).collect();
    let status = status_object(&c.here);
    assert!(stored.iter().all(|query| query["groupByField"] == json!(status) && query.get("groupByFieldName").is_none()), "{stored:?}");
}

#[test]
fn an_ai_instruction_edited_in_two_places_keeps_both() {
    let mut c = copies();
    let field = ok(c.here.create_field(
        c.table,
        &FieldSpec { options: json!({ "aiConfig": { "kind": "customize", "enabled": true, "prompt": "Write a summary" } }), ..field("Brief", "ai") },
    ))
    .id;
    let start = ok(c.here.export_kdm_state_changes(&c.there.kdm_state_version()));
    ok(c.there.import_kdm_state_changes(&start));
    let options = |prompt: &str| FieldPatch {
        options: Some(json!({ "aiConfig": { "kind": "customize", "enabled": true, "prompt": prompt } })),
        ..FieldPatch::default()
    };
    ok(c.here.update_field(c.table, field, &options("Write a short summary")));
    c.exchange();
    ok(c.there.update_field(c.table, field, &options("Write a short summary of the notes")));
    c.exchange();
    let (_, options, ai_prompt) = c.converged(field);
    assert_eq!(options["aiConfig"]["prompt"], "Write a short summary of the notes");
    assert_eq!(ai_prompt, "Write a short summary of the notes", "the instruction is the field's aiPrompt");
    // The options in the document hold no copy of it.
    let object = c.here.kdm_state().objects_of_type("Field").into_iter().find(|id| ok(c.here.kdm_state().get(id, "name")) == json!("brief"));
    let stored = ok(c.here.kdm_state().get(&object.unwrap_or_else(|| panic!("no brief field")), "options"));
    assert!(stored["aiConfig"].get("prompt").is_none(), "{stored}");
}
