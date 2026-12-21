//! The `kit.table` model on the KDM: typed writes, reads, imports, and repair.

#![allow(clippy::disallowed_methods, reason = "native timing tests read the clock")]

use std::fmt::Display;

use kition_kdm::testing::Rng;
use kition_kdm::{ActorId, DocId, KdmState, ObjectId, Origin, OriginKind, Tx};
use kition_table_file::kdm::model::{self, Anchor, BaseSpec, TableIds};
use kition_table_file::kdm::options::{IdKind, options_from_kdm, options_to_kdm};
use kition_table_file::kdm::read::{FieldData, ModelView};
use kition_table_file::kdm::{repair, schema};
use kition_table_file::{FIELD_TYPES, FieldPatch, FieldSpec, TableFileError, TablePatch, TableSpec, VIEW_TYPES, ViewPatch, ViewSpec};
use serde_json::{Map, Value, json};

#[track_caller]
fn ok<T, E: Display>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("unexpected error: {err}"),
    }
}

fn person() -> Origin {
    Origin::person("user:test")
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn new_kdm_state() -> KdmState {
    ok(KdmState::create(schema(), DocId::new(), ok(ActorId::from_u64(1))))
}

fn write<R>(kdm_state: &mut KdmState, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<R>) -> R {
    ok(model::transact(kdm_state, &person(), f))
}

/// The table's base, made as `TableFile::create_on` makes it: a `system("create")` step, which no
/// undo takes back.
fn base_in(kdm_state: &mut KdmState) -> ObjectId {
    ok(model::transact(kdm_state, &Origin::system("create"), |tx| model::create_base(tx, &BaseSpec { title: "Base".into(), ..BaseSpec::default() })))
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

fn view(title: &str, view_type: &str) -> ViewSpec {
    ViewSpec { title: title.into(), view_type: view_type.into(), config: Value::Null }
}

fn table_with(kdm_state: &mut KdmState, base: &ObjectId, spec: &TableSpec) -> TableIds {
    write(kdm_state, |tx| model::create_table(tx, base, spec, None))
}

/// A table with a primary "Name" text field, a "Notes" text field, and a grid view.
fn simple_table(kdm_state: &mut KdmState, base: &ObjectId, title: &str) -> TableIds {
    let spec = TableSpec {
        title: title.into(),
        fields: vec![FieldSpec { primary: true, ..field("Name", "text") }, field("Notes", "text")],
        views: vec![view("Grid", "grid")],
        ..TableSpec::default()
    };
    table_with(kdm_state, base, &spec)
}

fn records(kdm_state: &mut KdmState, table: &ObjectId, rows: Vec<Value>) -> Vec<ObjectId> {
    let rows: Vec<Map<String, Value>> = rows.into_iter().map(object).collect();
    write(kdm_state, |tx| model::create_records(tx, table, None, &rows, 1_000, "user:test"))
}

fn by_name<'a>(fields: &'a [FieldData], name: &str) -> &'a FieldData {
    fields.iter().find(|field| field.name == name).unwrap_or_else(|| panic!("no field named {name}"))
}

fn nth(ids: &[ObjectId], index: usize) -> ObjectId {
    ids.get(index).cloned().unwrap_or_else(|| panic!("no item {index} in {ids:?}"))
}

fn repair_now(kdm_state: &mut KdmState) -> bool {
    let changed = kdm_state.take_changed();
    ok(repair::run(kdm_state, &changed))
}

// ---------------------------------------------------------------------------
// Schema and single-KDM-state behavior.

#[test]
fn the_schema_parses_and_names_the_kit() {
    let schema = schema();
    assert_eq!(schema.kit, "kit.table");
    assert_eq!(schema.root, "Base");
    for ty in ["Base", "Table", "Field", "View", "Record", "Link", "Dashboard"] {
        assert!(schema.types.contains_key(ty), "{ty} is declared");
    }
}

#[test]
fn computed_field_types_are_exactly_the_derived_ones() {
    let computed: Vec<&str> = FIELD_TYPES.iter().copied().filter(|ty| model::is_computed(ty)).collect();
    assert_eq!(
        computed,
        vec!["formula", "linkToRecord", "lookup", "rollup", "createdTime", "lastModifiedTime", "createdBy", "lastModifiedBy", "autoNumber",]
    );
    assert!(!model::is_computed("ai"));
    assert!(!model::is_computed("attachment"));
}

#[test]
fn an_empty_table_spec_seeds_a_title_field_and_an_all_view() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = table_with(&mut kdm_state, &base, &TableSpec { title: "Tasks".into(), ..TableSpec::default() });
    let view = ModelView::new(&kdm_state);
    assert_eq!(view.base(), Some(base.clone()));
    assert_eq!(ok(view.tables()), vec![ids.table.clone()]);
    let table = ok(view.table(&ids.table));
    assert_eq!(table.name, "tasks");
    assert_eq!(table.title, "Tasks");
    let fields = ok(view.fields(&ids.table));
    assert_eq!(fields.len(), 1);
    let title = by_name(&fields, "title");
    assert_eq!((title.title.as_str(), title.field_type.as_str(), title.required), ("Title", "text", true));
    assert_eq!(table.primary_field, Some(title.id.clone()));
    assert_eq!(ids.fields, vec![title.id.clone()]);
    let views = ok(view.views(&ids.table));
    assert_eq!(views.len(), 1);
    let all = views.first().unwrap_or_else(|| panic!("a view"));
    assert_eq!((all.title.as_str(), all.view_type.as_str()), ("All", "grid"));
    assert!(!all.locked);
    assert_eq!(ids.views, vec![all.id.clone()]);
}

#[test]
fn every_field_type_and_view_type_round_trips() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let fields: Vec<FieldSpec> = FIELD_TYPES
        .iter()
        .enumerate()
        .map(|(index, ty)| FieldSpec {
            name: format!("f_{}", ty.to_ascii_lowercase()),
            title: format!("Field {ty}"),
            field_type: (*ty).into(),
            primary: index == 0,
            required: index % 3 == 0,
            readonly: index % 4 == 0,
            // An AI field's instruction is its action's (an `aiPrompt` needs `aiConfig.kind`), and
            // reads back in the options under the action's key.
            options: if *ty == "ai" {
                json!({ "index": index, "choices": ["A", "B"], "aiConfig": { "kind": "summarize", "summaryInstruction": "Summarize {f_text}" } })
            } else {
                json!({ "index": index, "choices": ["A", "B"] })
            },
            formula: if *ty == "formula" { "{f_number} * 2".into() } else { String::new() },
            ai_prompt: if *ty == "ai" { "Summarize {f_text}".into() } else { String::new() },
            meta: json!({ "hint": ty }),
            order: None,
        })
        .collect();
    let views: Vec<ViewSpec> = VIEW_TYPES
        .iter()
        .map(|ty| ViewSpec {
            title: format!("View {ty}"),
            view_type: (*ty).into(),
            config: json!({ "rowHeight": "tall", "sorts": [{ "field": null, "direction": "descending" }] }),
        })
        .collect();
    let ids = table_with(
        &mut kdm_state,
        &base,
        &TableSpec {
            name: "all_types".into(),
            title: "All types".into(),
            description: "Every type".into(),
            fields: fields.clone(),
            views: views.clone(),
            meta: json!({ "color": "blue" }),
        },
    );
    let read = ModelView::new(&kdm_state);
    let table = ok(read.table(&ids.table));
    assert_eq!((table.name.as_str(), table.description.as_str()), ("all_types", "Every type"));
    assert_eq!(table.meta, json!({ "color": "blue" }));
    let stored = ok(read.fields(&ids.table));
    assert_eq!(stored.len(), FIELD_TYPES.len());
    assert_eq!(stored.iter().map(|field| field.id.clone()).collect::<Vec<_>>(), ids.fields);
    for (spec, field) in fields.iter().zip(&stored) {
        assert_eq!(field.name, spec.name);
        assert_eq!(field.title, spec.title);
        assert_eq!(field.field_type, spec.field_type);
        assert_eq!(field.required, spec.required);
        let forced = spec.field_type == "formula" || spec.field_type == "ai";
        assert_eq!(field.readonly, spec.readonly || forced, "{}", spec.field_type);
        assert_eq!(field.options, spec.options);
        assert_eq!(field.formula, spec.formula);
        assert_eq!(field.ai_prompt, spec.ai_prompt);
        assert_eq!(field.meta, spec.meta);
    }
    assert_eq!(table.primary_field, Some(nth(&ids.fields, 0)));
    let stored_views = ok(read.views(&ids.table));
    assert_eq!(stored_views.len(), VIEW_TYPES.len());
    for (spec, view) in views.iter().zip(&stored_views) {
        assert_eq!(view.title, spec.title);
        assert_eq!(view.view_type, spec.view_type);
        assert_eq!(view.config, spec.config);
        assert!(view.widths.is_empty() && view.hidden.is_empty());
    }

    // One record with a value for every field: computed types are never stored.
    let mut row = Map::new();
    for (field, spec) in stored.iter().zip(&fields) {
        let value = match spec.field_type.as_str() {
            "number" | "rating" => json!(4),
            "checkbox" => json!(true),
            "multiSelect" => json!(["A", "B"]),
            "attachment" => json!([{ "name": "a.png", "url": "kition://a.png", "sizeBytes": 3 }]),
            "user" => json!([{ "id": "u1", "name": "Ann" }]),
            other => json!(format!("value of {other}")),
        };
        row.insert(field.id.to_string(), value);
    }
    let created = write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, None, std::slice::from_ref(&row), 42, "user:ann"));
    let record = nth(&created, 0);
    assert_eq!(record.as_str().len(), 22, "a record id is a UUID v7 in the KDM's compact form");
    let read = ModelView::new(&kdm_state);
    let expected: Map<String, Value> = row
        .iter()
        .filter(|(key, _)| {
            let field = stored.iter().find(|field| field.id.as_str() == key.as_str()).unwrap_or_else(|| panic!("field {key}"));
            !model::is_computed(&field.field_type)
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    assert_eq!(expected.len(), FIELD_TYPES.len() - 9);
    assert_eq!(ok(read.cells(&record)), expected);
    let data = ok(read.record(&record));
    assert_eq!((data.created_at, data.created_by.as_str()), (42, "user:ann"));
    assert_eq!(data.cells, expected);
    assert_eq!(ok(read.record_ids(&ids.table)), vec![record.clone()]);
    let all = ok(read.records(&ids.table));
    assert_eq!(all.len(), 1);
    assert_eq!(all.first().map(|data| data.cells.clone()), Some(expected));
}

#[test]
fn rich_field_and_view_shapes_round_trip() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let companies = simple_table(&mut kdm_state, &base, "Companies");
    let ai_config = json!({
        "kind": "imageCustomization",
        "sourceFieldTitle": "Face Photo",
        "prompt": "Make a cover",
        "enabled": true,
        "autoUpdate": true,
        "n": 2,
        "quality": "high",
        "aspectRatio": "16:9",
    });
    let fields = vec![
        FieldSpec { primary: true, ..field("Company", "text") },
        FieldSpec { options: json!({ "choices": ["1–10", "11–50", "51–200"] }), ..field("Company size", "singleSelect") },
        FieldSpec { options: json!({ "choices": ["CRM", "Operations"] }), ..field("Use case", "multiSelect") },
        FieldSpec {
            name: "thumbnail_16_9".into(),
            options: json!({ "description": "Two variants", "aiConfig": ai_config }),
            ..field("Thumbnail (16:9)", "attachment")
        },
        FieldSpec { options: json!({ "dateFormat": "yearMonthDayDash" }), ..field("Start Date", "date") },
        FieldSpec { options: json!({ "targetTable": companies.table.as_str(), "allowMultiple": true }), ..field("Parent", "linkToRecord") },
        FieldSpec { options: json!({ "max": 5, "icon": "star" }), ..field("Score", "rating") },
        FieldSpec { options: json!({ "label": "Open", "action": { "kind": "openUrl", "url": "https://example.com" } }), ..field("Open", "button") },
    ];
    let views = vec![
        view("Grid", "grid"),
        ViewSpec { config: json!({ "groupBy": "company_size", "cardFields": ["company"] }), ..view("Pipeline", "kanban") },
        ViewSpec { config: json!({ "date_field": "start_date" }), ..view("Calendar", "calendar") },
        view("Gallery", "gallery"),
    ];
    let leads =
        table_with(&mut kdm_state, &base, &TableSpec { title: "Leads".into(), fields: fields.clone(), views: views.clone(), ..TableSpec::default() });
    let read = ModelView::new(&kdm_state);
    let stored = ok(read.fields(&leads.table));
    let names: Vec<&str> = stored.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, vec!["company", "company_size", "use_case", "thumbnail_16_9", "start_date", "parent", "score", "open"]);
    for (spec, field) in fields.iter().zip(&stored) {
        assert_eq!(field.options, spec.options, "{}", spec.title);
    }
    let stored_views = ok(read.views(&leads.table));
    for (spec, view) in views.iter().zip(&stored_views) {
        assert_eq!((&view.title, &view.view_type, &view.config), (&spec.title, &spec.view_type, &spec.config));
    }
    assert_eq!(ok(read.field_by_name(&leads.table, "parent")), Some(by_name(&stored, "parent").id.clone()));
    assert_eq!(ok(read.field_by_name(&leads.table, "nope")), None);

    // Links between the two tables.
    let link_field = by_name(&stored, "parent").id.clone();
    let targets = records(&mut kdm_state, &companies.table, vec![json!({}), json!({}), json!({})]);
    let lead = nth(&records(&mut kdm_state, &leads.table, vec![json!({})]), 0);
    write(&mut kdm_state, |tx| model::replace_links(tx, &lead, &link_field, &[nth(&targets, 2), nth(&targets, 0)]));
    let read = ModelView::new(&kdm_state);
    assert_eq!(ok(read.links_from(&lead, &link_field)), vec![nth(&targets, 2), nth(&targets, 0)]);
    assert_eq!(ok(read.links_to(&nth(&targets, 0))), vec![(lead.clone(), link_field.clone())]);
    assert!(ok(read.links_to(&nth(&targets, 1))).is_empty());
    assert_eq!(ok(read.links()).len(), 2);
}

#[test]
fn field_names_are_unique_within_a_table_and_order_inserts() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let (a, b, c) = write(&mut kdm_state, |tx| {
        let a = model::create_field(tx, &ids.table, &field("Status", "singleSelect"))?;
        let b = model::create_field(tx, &ids.table, &field("Status", "text"))?;
        let c = model::create_field(tx, &ids.table, &FieldSpec { order: Some(1), ..field("First", "text") })?;
        Ok((a, b, c))
    });
    let read = ModelView::new(&kdm_state);
    let fields = ok(read.fields(&ids.table));
    let order: Vec<(String, ObjectId)> = fields.iter().map(|field| (field.name.clone(), field.id.clone())).collect();
    assert_eq!(
        order,
        vec![
            ("first".to_owned(), c),
            ("name".to_owned(), nth(&ids.fields, 0)),
            ("notes".to_owned(), nth(&ids.fields, 1)),
            ("status".to_owned(), a),
            ("status_2".to_owned(), b),
        ]
    );
    // A second table may reuse a table name only with a suffix.
    let again = simple_table(&mut kdm_state, &base, "T");
    assert_eq!(ok(ModelView::new(&kdm_state).table(&again.table)).name, "t_2");
}

#[test]
fn updates_patch_tables_fields_and_views() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let name = nth(&ids.fields, 0);
    let notes = nth(&ids.fields, 1);
    let grid = nth(&ids.views, 0);
    write(&mut kdm_state, |tx| {
        model::update_table(
            tx,
            &ids.table,
            &TablePatch {
                title: Some("  Renamed ".into()),
                description: Some("About".into()),
                meta: Some(json!({ "k": 1 })),
                primary_field_id: None,
            },
            Some(&notes),
        )?;
        model::update_field(
            tx,
            &notes,
            &FieldPatch {
                title: Some("Summary".into()),
                field_type: Some("formula".into()),
                formula: Some("{name}".into()),
                options: Some(json!({ "precision": 2 })),
                ..FieldPatch::default()
            },
        )?;
        model::update_view(
            tx,
            &grid,
            &ViewPatch { title: Some("Board".into()), view_type: Some("kanban".into()), config: Some(json!({ "groupBy": "name" })) },
        )?;
        model::set_view_width(tx, &grid, &name, 5)?;
        model::set_view_width(tx, &grid, &notes, 5000)?;
        model::set_view_hidden(tx, &grid, &notes, true)
    });
    let read = ModelView::new(&kdm_state);
    let table = ok(read.table(&ids.table));
    assert_eq!((table.title.as_str(), table.description.as_str()), ("Renamed", "About"));
    assert_eq!(table.meta, json!({ "k": 1 }));
    assert_eq!(table.primary_field, Some(notes.clone()));
    let summary = ok(read.field(&notes));
    assert_eq!((summary.title.as_str(), summary.field_type.as_str(), summary.readonly, summary.name.as_str()), ("Summary", "formula", true, "notes"));
    assert_eq!(summary.options, json!({ "precision": 2 }));
    let board = ok(read.view(&grid));
    assert_eq!((board.title.as_str(), board.view_type.as_str()), ("Board", "kanban"));
    // The hidden column is the config's too: one representation (`View.hiddenFields`).
    assert_eq!(board.config, json!({ "groupBy": "name", "hiddenFields": [notes.as_str()] }));
    assert_eq!(board.widths.get(&name), Some(&40));
    assert_eq!(board.widths.get(&notes), Some(&1200));
    assert_eq!(board.hidden.get(&notes), Some(&true));

    // Refusals: an unknown type, unsetting the primary field, a primary field of another table.
    let bad_type = model::transact(&mut kdm_state, &person(), |tx| {
        model::update_field(tx, &name, &FieldPatch { field_type: Some("nope".into()), ..FieldPatch::default() })
    });
    assert!(matches!(bad_type, Err(TableFileError::Invalid(_))));
    let unset = model::transact(&mut kdm_state, &person(), |tx| {
        model::update_field(tx, &notes, &FieldPatch { is_primary: Some(false), ..FieldPatch::default() })
    });
    assert!(matches!(unset, Err(TableFileError::Invalid(_))));
    let other = simple_table(&mut kdm_state, &base, "Other");
    let foreign =
        model::transact(&mut kdm_state, &person(), |tx| model::update_table(tx, &ids.table, &TablePatch::default(), Some(&nth(&other.fields, 0))));
    assert!(matches!(foreign, Err(TableFileError::NotFound)));
    // `isPrimary` on a field moves the table's primary field.
    write(&mut kdm_state, |tx| model::update_field(tx, &name, &FieldPatch { is_primary: Some(true), ..FieldPatch::default() }));
    assert_eq!(ok(ModelView::new(&kdm_state).table(&ids.table)).primary_field, Some(name));
}

#[test]
fn deleting_a_field_refuses_the_primary_and_hides_its_cells() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let name = nth(&ids.fields, 0);
    let notes = nth(&ids.fields, 1);
    let record = nth(&records(&mut kdm_state, &ids.table, vec![json!({ name.as_str(): "a", notes.as_str(): "b" })]), 0);
    let refused = model::transact(&mut kdm_state, &person(), |tx| model::delete_field(tx, &ids.table, &name));
    assert!(matches!(refused, Err(TableFileError::Invalid(_))));
    write(&mut kdm_state, |tx| model::delete_field(tx, &ids.table, &notes));
    let read = ModelView::new(&kdm_state);
    assert_eq!(ok(read.fields(&ids.table)).len(), 1);
    assert_eq!(ok(read.cells(&record)), object(json!({ name.as_str(): "a" })));
    // The stored cell stays, so a concurrent edit of it still merges.
    assert_eq!(ok(kdm_state.map_get(&record, "values", notes.as_str())), json!("b"));
}

#[test]
fn records_insert_at_anchors_and_move() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let first = records(&mut kdm_state, &ids.table, vec![json!({}), json!({}), json!({})]);
    let (a, b, c) = (nth(&first, 0), nth(&first, 1), nth(&first, 2));
    let before_b = write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, Some(&Anchor::Before(b.clone())), &[Map::new()], 1, ""));
    let after_c =
        write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, Some(&Anchor::After(c.clone())), &[Map::new(), Map::new()], 1, ""));
    let (x, y, z) = (nth(&before_b, 0), nth(&after_c, 0), nth(&after_c, 1));
    let list = |kdm_state: &KdmState| ok(ModelView::new(kdm_state).record_ids(&ids.table));
    assert_eq!(list(&kdm_state), vec![a.clone(), x.clone(), b.clone(), c.clone(), y.clone(), z.clone()]);
    write(&mut kdm_state, |tx| model::move_records(tx, &ids.table, &[a.clone(), c.clone()], Some(&z)));
    assert_eq!(list(&kdm_state), vec![x.clone(), b.clone(), y.clone(), a.clone(), c.clone(), z.clone()]);
    write(&mut kdm_state, |tx| model::move_records(tx, &ids.table, std::slice::from_ref(&x), None));
    assert_eq!(list(&kdm_state), vec![b.clone(), y.clone(), a.clone(), c.clone(), z.clone(), x.clone()]);
    // Fields move the same way, by target index among the rest.
    let extra = write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &field("Extra", "text")));
    write(&mut kdm_state, |tx| model::move_fields(tx, &ids.table, std::slice::from_ref(&extra), 0));
    let fields: Vec<ObjectId> = ok(ModelView::new(&kdm_state).fields(&ids.table)).into_iter().map(|field| field.id).collect();
    assert_eq!(fields, vec![extra, nth(&ids.fields, 0), nth(&ids.fields, 1)]);
    let missing = model::transact(&mut kdm_state, &person(), |tx| {
        model::create_records(tx, &ids.table, Some(&Anchor::After(ObjectId::new())), &[Map::new()], 1, "")
    });
    assert!(matches!(missing, Err(TableFileError::NotFound)));
}

#[test]
fn set_cells_writes_only_what_differs() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = table_with(
        &mut kdm_state,
        &base,
        &TableSpec {
            title: "T".into(),
            fields: vec![field("Name", "text"), field("Count", "number"), field("Total", "formula")],
            ..TableSpec::default()
        },
    );
    let (name, count, total) = (nth(&ids.fields, 0), nth(&ids.fields, 1), nth(&ids.fields, 2));
    let record = nth(&records(&mut kdm_state, &ids.table, vec![json!({})]), 0);
    write(&mut kdm_state, |tx| {
        model::set_cells(tx, &ids.table, &record, &object(json!({ name.as_str(): "a", count.as_str(): 2, total.as_str(): 9, "unknown": 1 })))
    });
    assert_eq!(ok(ModelView::new(&kdm_state).cells(&record)), object(json!({ name.as_str(): "a", count.as_str(): 2 })));
    assert_eq!(ok(kdm_state.map_get(&record, "values", total.as_str())), Value::Null);
    // The same values (2.0 equals 2) write nothing at all.
    let version = kdm_state.version();
    write(&mut kdm_state, |tx| model::set_cells(tx, &ids.table, &record, &object(json!({ name.as_str(): "a", count.as_str(): 2.0 }))));
    assert_eq!(kdm_state.version(), version);
    // Null clears.
    write(&mut kdm_state, |tx| model::set_cells(tx, &ids.table, &record, &object(json!({ name.as_str(): null }))));
    assert_eq!(ok(ModelView::new(&kdm_state).cells(&record)), object(json!({ count.as_str(): 2 })));
}

#[test]
fn replace_links_changes_only_the_difference() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let link = write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &field("Related", "linkToRecord")));
    let rows = records(&mut kdm_state, &ids.table, vec![json!({}), json!({}), json!({}), json!({})]);
    let (from, a, b, c) = (nth(&rows, 0), nth(&rows, 1), nth(&rows, 2), nth(&rows, 3));
    write(&mut kdm_state, |tx| model::replace_links(tx, &from, &link, &[a.clone(), b.clone()]));
    let before: Vec<ObjectId> = ok(ModelView::new(&kdm_state).links()).into_iter().filter(|data| data.to == b).map(|data| data.id).collect();
    write(&mut kdm_state, |tx| model::replace_links(tx, &from, &link, &[b.clone(), c.clone(), b.clone()]));
    let read = ModelView::new(&kdm_state);
    assert_eq!(ok(read.links_from(&from, &link)), vec![b.clone(), c.clone()]);
    let after: Vec<ObjectId> = ok(read.links()).into_iter().filter(|data| data.to == b).map(|data| data.id).collect();
    assert_eq!(before, after, "the kept link object is the same");
    let version = kdm_state.version();
    write(&mut kdm_state, |tx| model::replace_links(tx, &from, &link, &[b.clone(), c.clone()]));
    assert_eq!(kdm_state.version(), version, "no difference, no change");
    let not_link = model::transact(&mut kdm_state, &person(), |tx| model::replace_links(tx, &from, &nth(&ids.fields, 0), std::slice::from_ref(&a)));
    assert!(matches!(not_link, Err(TableFileError::Invalid(_))));
}

fn circular(result: kition_table_file::Result<ObjectId>) -> bool {
    matches!(&result, Err(TableFileError::Invalid(message)) if message.starts_with("circular reference"))
}

fn try_field(kdm_state: &mut KdmState, table: &ObjectId, spec: FieldSpec) -> kition_table_file::Result<ObjectId> {
    model::transact(kdm_state, &person(), |tx| model::create_field(tx, table, &spec))
}

fn with_options(title: &str, field_type: &str, options: Value) -> FieldSpec {
    FieldSpec { options, ..field(title, field_type) }
}

#[test]
fn circular_references_are_refused() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let tasks = simple_table(&mut kdm_state, &base, "Tasks");
    let people = simple_table(&mut kdm_state, &base, "People");
    let to_people = write(&mut kdm_state, |tx| {
        model::create_field(tx, &tasks.table, &with_options("Owner", "linkToRecord", json!({ "targetTable": people.table.as_str() })))
    });
    let to_tasks = write(&mut kdm_state, |tx| {
        model::create_field(tx, &people.table, &with_options("Tasks", "linkToRecord", json!({ "targetTable": tasks.table.as_str() })))
    });
    let self_link = write(&mut kdm_state, |tx| {
        model::create_field(tx, &tasks.table, &with_options("Parent", "linkToRecord", json!({ "targetTable": tasks.table.as_str() })))
    });

    // A formula naming itself, or two formulas naming each other.
    let selfish = FieldSpec { formula: "{me} + 1".into(), ..field("Me", "formula") };
    assert!(circular(try_field(&mut kdm_state, &tasks.table, selfish)));
    let first =
        write(&mut kdm_state, |tx| model::create_field(tx, &tasks.table, &FieldSpec { formula: "{second} + 1".into(), ..field("First", "formula") }));
    let second = FieldSpec { formula: "{first} + 1".into(), ..field("Second", "formula") };
    assert!(circular(try_field(&mut kdm_state, &tasks.table, second)));
    // A name inside a string literal is not a reference.
    let quoted = FieldSpec { formula: "concat('{first}', {notes})".into(), ..field("Quoted", "formula") };
    assert!(try_field(&mut kdm_state, &tasks.table, quoted).is_ok());

    // A lookup of itself through a link to its own table.
    let lookup = write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &with_options("Up", "lookup", json!({ "linkField": self_link.as_str(), "targetField": first.as_str() })),
        )
    });
    let refused = model::transact(&mut kdm_state, &person(), |tx| {
        model::update_field(
            tx,
            &lookup,
            &FieldPatch { options: Some(json!({ "linkField": self_link.as_str(), "targetField": lookup.as_str() })), ..FieldPatch::default() },
        )
        .map(|()| lookup.clone())
    });
    assert!(circular(refused));

    // Two lookups across tables reading each other.
    let back = write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &people.table,
            &with_options("Task up", "lookup", json!({ "linkField": to_tasks.as_str(), "targetField": lookup.as_str() })),
        )
    });
    let mutual = with_options("Owner back", "lookup", json!({ "linkField": to_people.as_str(), "targetField": back.as_str() }));
    let mutual_id = try_field(&mut kdm_state, &tasks.table, mutual.clone());
    assert!(mutual_id.is_ok(), "no cycle yet: Up reads First");
    // ... until Up reads Owner back, which reads Task up, which reads Up.
    let refused = model::transact(&mut kdm_state, &person(), |tx| {
        let target = ok(mutual_id.as_ref().map_err(ToString::to_string)).clone();
        model::update_field(
            tx,
            &lookup,
            &FieldPatch { options: Some(json!({ "linkField": self_link.as_str(), "targetField": target.as_str() })), ..FieldPatch::default() },
        )
        .map(|()| target)
    });
    assert!(circular(refused));

    // A rollup of whole records of its own table, and two rollups reading each other.
    let whole = with_options("All", "rollup", json!({ "linkField": self_link.as_str(), "aggregation": "count" }));
    assert!(circular(try_field(&mut kdm_state, &tasks.table, whole)));
    let count = write(&mut kdm_state, |tx| {
        model::create_field(
            tx,
            &people.table,
            &with_options("Count", "rollup", json!({ "linkField": to_tasks.as_str(), "targetField": first.as_str(), "aggregation": "sum" })),
        )
    });
    let reads_count =
        with_options("Owner count", "rollup", json!({ "linkField": to_people.as_str(), "targetField": count.as_str(), "aggregation": "sum" }));
    let reads_count = ok(try_field(&mut kdm_state, &tasks.table, reads_count));
    let refused = model::transact(&mut kdm_state, &person(), |tx| {
        model::update_field(
            tx,
            &count,
            &FieldPatch {
                options: Some(json!({ "linkField": to_tasks.as_str(), "targetField": reads_count.as_str(), "aggregation": "sum" })),
                ..FieldPatch::default()
            },
        )
        .map(|()| count.clone())
    });
    assert!(circular(refused));

    // A running total is circular per field, though not per record.
    let cum =
        write(&mut kdm_state, |tx| model::create_field(tx, &tasks.table, &FieldSpec { formula: "{prev_cum} + 1".into(), ..field("Cum", "formula") }));
    let prev = with_options("Prev cum", "rollup", json!({ "linkField": self_link.as_str(), "targetField": cum.as_str(), "aggregation": "sum" }));
    assert!(circular(try_field(&mut kdm_state, &tasks.table, prev)));

    // A table spec with formulas naming each other.
    let refused = model::transact(&mut kdm_state, &person(), |tx| {
        model::create_table(
            tx,
            &base,
            &TableSpec {
                title: "Loop".into(),
                fields: vec![
                    FieldSpec { formula: "{b}".into(), ..field("A", "formula") },
                    FieldSpec { formula: "{a}".into(), ..field("B", "formula") },
                ],
                ..TableSpec::default()
            },
            None,
        )
        .map(|ids| ids.table)
    });
    assert!(circular(refused));
}

#[test]
fn deleting_records_and_tables_removes_their_links() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let one = simple_table(&mut kdm_state, &base, "One");
    let two = simple_table(&mut kdm_state, &base, "Two");
    let link = write(&mut kdm_state, |tx| model::create_field(tx, &one.table, &field("Two", "linkToRecord")));
    let from = records(&mut kdm_state, &one.table, vec![json!({}), json!({})]);
    let to = records(&mut kdm_state, &two.table, vec![json!({}), json!({})]);
    write(&mut kdm_state, |tx| {
        model::replace_links(tx, &nth(&from, 0), &link, &to)?;
        model::replace_links(tx, &nth(&from, 1), &link, &to)
    });
    assert_eq!(ok(ModelView::new(&kdm_state).links()).len(), 4);
    let deleted = write(&mut kdm_state, |tx| model::delete_records(tx, &two.table, &[nth(&to, 0), ObjectId::new()]));
    assert_eq!(deleted, 1);
    let read = ModelView::new(&kdm_state);
    assert_eq!(ok(read.links()).len(), 2);
    assert_eq!(ok(read.record_ids(&two.table)), vec![nth(&to, 1)]);
    assert!(!kdm_state.exists(&nth(&to, 0)));
    write(&mut kdm_state, |tx| model::delete_table(tx, &base, &two.table));
    let read = ModelView::new(&kdm_state);
    assert!(ok(read.links()).is_empty());
    assert_eq!(ok(read.tables()), vec![one.table.clone()]);
    for id in two.fields.iter().chain(&two.views).chain(&to) {
        assert!(!kdm_state.exists(id));
    }
    assert!(!kdm_state.exists(&two.table));
    // Deleting a view.
    write(&mut kdm_state, |tx| model::delete_view(tx, &one.table, &nth(&one.views, 0)));
    assert!(ok(ModelView::new(&kdm_state).views(&one.table)).is_empty());
}

#[test]
fn dashboards_upsert_and_delete() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let widgets = object(json!({
        "w1": { "id": "w1", "title": "Count", "kind": "metric", "query": { "aggregation": "count" } },
        "w2": { "id": "w2", "title": "By stage", "kind": "bar", "query": { "aggregation": "count", "groupByFieldName": "stage" } },
    }));
    let config =
        json!({ "title": "Sales", "order": 1, "sourceTable": "t", "layout": [{ "widgetId": "w1", "x": 0, "y": 0, "width": 3, "height": 2 }] });
    let id = write(&mut kdm_state, |tx| model::upsert_dashboard(tx, &base, None, "Sales", config.clone(), &widgets));
    let chosen = ObjectId::from_string("dashboard-ops");
    write(&mut kdm_state, |tx| model::upsert_dashboard(tx, &base, Some(&chosen), "Ops", Value::Null, &Map::new()));
    let mut next = widgets.clone();
    next.remove("w2");
    next.insert("w3".into(), json!({ "id": "w3", "kind": "pie" }));
    write(&mut kdm_state, |tx| model::upsert_dashboard(tx, &base, Some(&id), "Sales 2", config.clone(), &next));
    let read = ModelView::new(&kdm_state);
    let dashboards = ok(read.dashboards());
    assert_eq!(
        dashboards.iter().map(|data| (data.id.clone(), data.name.clone())).collect::<Vec<_>>(),
        vec![(id.clone(), "Sales 2".to_owned()), (chosen.clone(), "Ops".to_owned())]
    );
    let sales = dashboards.first().unwrap_or_else(|| panic!("a dashboard"));
    assert_eq!(sales.config, config);
    assert_eq!(sales.widgets, next);
    write(&mut kdm_state, |tx| model::delete_dashboard(tx, &base, &id));
    let dashboards = ok(ModelView::new(&kdm_state).dashboards());
    assert_eq!(dashboards.len(), 1);
    assert!(!kdm_state.exists(&id));
}

#[test]
fn a_failed_model_call_changes_nothing() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let version = kdm_state.version();
    let failed = model::transact(&mut kdm_state, &person(), |tx| {
        model::create_field(tx, &ids.table, &field("Fine", "text"))?;
        model::delete_field(tx, &ids.table, &nth(&ids.fields, 0))
    });
    assert!(matches!(failed, Err(TableFileError::Invalid(_))));
    assert_eq!(kdm_state.version(), version);
}

// ---------------------------------------------------------------------------
// Repair.

#[test]
fn repair_fixes_lists_primary_fields_and_links() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let link = write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &field("Rel", "linkToRecord")));
    let rows = records(&mut kdm_state, &ids.table, vec![json!({}), json!({})]);
    let (a, b) = (nth(&rows, 0), nth(&rows, 1));
    write(&mut kdm_state, |tx| model::replace_links(tx, &a, &link, std::slice::from_ref(&b)));
    repair_now(&mut kdm_state);
    assert!(!repair_now(&mut kdm_state), "a valid document needs no repair");
    let name = nth(&ids.fields, 0);
    let other = simple_table(&mut kdm_state, &base, "Other");
    // Break the document behind the model's back: a duplicate record entry, an entry naming no
    // object, the primary field deleted, a dangling link, a duplicate link, and orphans (a
    // record, a field, a table, and a dashboard nothing lists, and a link to the orphan record).
    let orphans = ok(kdm_state.transact(&person(), |tx| {
        tx.list_insert(&ids.table, "records", 2, &a)?;
        tx.list_insert(&ids.table, "records", 0, &ObjectId::from_string("ghost"))?;
        let index = tx.list_items(&ids.table, "fields")?.iter().position(|id| *id == name).unwrap_or_default();
        tx.list_remove(&ids.table, "fields", index)?;
        tx.delete(&name)?;
        let mut ends = Map::new();
        ends.insert("from".into(), json!(a.as_str()));
        ends.insert("field".into(), json!(link.as_str()));
        ends.insert("to".into(), json!("missing-record"));
        tx.create("Link", ends.clone())?;
        ends.insert("to".into(), json!(b.as_str()));
        tx.create("Link", ends.clone())?;
        let record = tx.create_with_id(
            "Record",
            &ObjectId::from_string("orphan-record"),
            object(json!({ "createdAt": "1970-01-01T00:00:00.001Z", "createdBy": "" })),
        )?;
        ends.insert("to".into(), json!(record.as_str()));
        tx.create("Link", ends)?;
        let field = tx.create(
            "Field",
            object(json!({ "name": "x", "title": "X", "kind": "text", "required": false,
                "readonly": false, "formula": "" })),
        )?;
        let table = tx.create("Table", object(json!({ "name": "lost", "title": "Lost", "description": "" })))?;
        let dashboard = tx.create("Dashboard", object(json!({ "title": "lost" })))?;
        // The other table's list removed from the base: the table and its contents are orphans.
        let index = tx.list_items(&base, "tables")?.iter().position(|id| *id == other.table).unwrap_or_default();
        tx.list_remove(&base, "tables", index)?;
        Ok(vec![record, field, table, dashboard])
    }));
    assert!(repair_now(&mut kdm_state));
    let read = ModelView::new(&kdm_state);
    assert_eq!(ok(read.record_ids(&ids.table)), vec![a.clone(), b.clone()]);
    // The repeated entry stays (which copy to drop depends on the KDM state); readers skip it.
    assert_eq!(ok(kdm_state.list(&ids.table, "records")), vec![a.clone(), b.clone(), a.clone()]);
    assert_eq!(ok(read.table(&ids.table)).primary_field, Some(nth(&ids.fields, 1)));
    assert_eq!(ok(read.links()).len(), 1);
    assert_eq!(ok(read.links_from(&a, &link)), vec![b.clone()]);
    assert_eq!(kdm_state.objects_of_type("Link").len(), 1);
    for orphan in orphans.iter().chain(std::iter::once(&other.table)).chain(&other.fields).chain(&other.views) {
        assert!(!kdm_state.exists(orphan), "{orphan} is collected");
    }
    assert!(!repair_now(&mut kdm_state));
}

#[test]
fn readers_and_positions_use_the_first_of_repeated_entries() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let rows = records(&mut kdm_state, &ids.table, vec![json!({}), json!({}), json!({})]);
    let (a, b, c) = (nth(&rows, 0), nth(&rows, 1), nth(&rows, 2));
    // Raw [a, b, a, c]: readers see [a, b, c].
    ok(kdm_state.transact(&person(), |tx| tx.list_insert(&ids.table, "records", 2, &a)));
    let list = |kdm_state: &KdmState| ok(ModelView::new(kdm_state).record_ids(&ids.table));
    assert_eq!(list(&kdm_state), vec![a.clone(), b.clone(), c.clone()]);
    write(&mut kdm_state, |tx| model::move_records(tx, &ids.table, std::slice::from_ref(&a), None));
    assert_eq!(list(&kdm_state), vec![b.clone(), c.clone(), a.clone()]);
    assert_eq!(ok(kdm_state.list(&ids.table, "records")).len(), 4, "no copy is removed");
    write(&mut kdm_state, |tx| model::move_records(tx, &ids.table, std::slice::from_ref(&a), Some(&c)));
    assert_eq!(list(&kdm_state), vec![b.clone(), a.clone(), c.clone()]);
    let created = write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, Some(&Anchor::After(a.clone())), &[Map::new()], 1, ""));
    assert_eq!(list(&kdm_state), vec![b.clone(), a.clone(), nth(&created, 0), c.clone()]);
    // A field created at a position counts live fields only.
    let extra = write(&mut kdm_state, |tx| {
        // Raw [ghost, name, notes, name]: live [name, notes].
        tx.list_insert(&ids.table, "fields", 0, &ObjectId::from_string("ghost"))?;
        tx.list_insert(&ids.table, "fields", 3, &nth(&ids.fields, 0))?;
        model::create_field(tx, &ids.table, &FieldSpec { order: Some(2), ..field("Extra", "text") })
    });
    let fields: Vec<ObjectId> = ok(ModelView::new(&kdm_state).fields(&ids.table)).into_iter().map(|field| field.id).collect();
    assert_eq!(fields, vec![nth(&ids.fields, 0), extra, nth(&ids.fields, 1)]);
}

#[test]
fn links_group_by_field() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    let link = write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &field("Rel", "linkToRecord")));
    let rows = records(&mut kdm_state, &ids.table, vec![json!({}), json!({}), json!({})]);
    let (a, b, c) = (nth(&rows, 0), nth(&rows, 1), nth(&rows, 2));
    write(&mut kdm_state, |tx| model::replace_links_many(tx, &link, &[(a.clone(), vec![b.clone(), c.clone()]), (b.clone(), vec![c.clone()])]));
    let grouped = ok(ModelView::new(&kdm_state).links_of_field(&link));
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped.get(&a), Some(&vec![b.clone(), c.clone()]));
    assert_eq!(grouped.get(&b), Some(&vec![c.clone()]));
    let read = ModelView::new(&kdm_state);
    let mut to_c = ok(read.links_to(&c));
    to_c.sort();
    let mut expected = vec![(a.clone(), link.clone()), (b.clone(), link.clone())];
    expected.sort();
    assert_eq!(to_c, expected);
}

#[test]
fn options_convert_between_relational_and_object_ids() {
    let table = ObjectId::from_string("table-a");
    let field = ObjectId::from_string("field-b");
    let resolve = |kind: IdKind, id: i64| match (kind, id) {
        (IdKind::Table, 3) => Some(table.clone()),
        (IdKind::Field, 7) => Some(field.clone()),
        _ => None,
    };
    let relational = json!({
        "targetTable": 3,
        "symmetricField": null,
        "linkField": "7",
        "targetField": 0,
        "allowMultiple": false,
        "aiConfig": { "kind": "summarize", "sourceField": 7 },
    });
    let kdm = ok(options_to_kdm(&relational, resolve));
    assert_eq!(
        kdm,
        json!({
            "targetTable": "table-a",
            "symmetricField": null,
            "linkField": "field-b",
            "targetField": null,
            "allowMultiple": false,
            "aiConfig": { "kind": "summarize", "sourceField": "field-b" },
        })
    );
    let local = |id: &ObjectId| match id.as_str() {
        "table-a" => Some(3),
        "field-b" => Some(7),
        _ => None,
    };
    assert_eq!(
        options_from_kdm(&kdm, local),
        json!({
            "targetTable": 3,
            "symmetricField": null,
            "linkField": 7,
            "targetField": null,
            "allowMultiple": false,
            "aiConfig": { "kind": "summarize", "sourceField": 7 },
        })
    );
    let dashboard = ok(options_to_kdm(&json!({ "sourceTable": 3, "order": 1 }), resolve));
    assert_eq!(dashboard, json!({ "sourceTable": "table-a", "order": 1 }));
    // A dangling reference reads back as null.
    assert_eq!(options_from_kdm(&json!({ "targetTable": "gone" }), local), json!({ "targetTable": null }));
    for bad in [json!({ "targetTable": 99 }), json!({ "linkField": "x" })] {
        assert!(matches!(options_to_kdm(&bad, resolve), Err(TableFileError::Invalid(_))));
    }
    assert_eq!(ok(options_to_kdm(&Value::Null, resolve)), Value::Null);
}

#[test]
fn relational_ids_and_foreign_records_are_refused() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let one = simple_table(&mut kdm_state, &base, "One");
    let two = simple_table(&mut kdm_state, &base, "Two");
    let refused = model::transact(&mut kdm_state, &person(), |tx| {
        model::update_table(tx, &one.table, &TablePatch { primary_field_id: Some(1), ..TablePatch::default() }, None)
    });
    assert!(matches!(refused, Err(TableFileError::Invalid(_))));
    let relational = model::transact(&mut kdm_state, &person(), |tx| {
        model::create_field(tx, &one.table, &FieldSpec { options: json!({ "aiConfig": { "sourceField": 1 } }), ..field("AI", "ai") })
    });
    assert!(matches!(relational, Err(TableFileError::Invalid(_))));
    let relational =
        model::transact(&mut kdm_state, &person(), |tx| model::upsert_dashboard(tx, &base, None, "D", json!({ "sourceTable": 1 }), &Map::new()));
    assert!(matches!(relational, Err(TableFileError::Invalid(_))));
    let record = nth(&records(&mut kdm_state, &two.table, vec![json!({})]), 0);
    let foreign = model::transact(&mut kdm_state, &person(), |tx| {
        model::set_cells(tx, &one.table, &record, &object(json!({ nth(&one.fields, 0).as_str(): "x" })))
    });
    assert!(matches!(foreign, Err(TableFileError::NotFound)));
    // Cells keyed by another table's field are not that record's cells.
    write(&mut kdm_state, |tx| {
        model::set_cells(tx, &two.table, &record, &object(json!({ nth(&one.fields, 0).as_str(): "x", nth(&two.fields, 0).as_str(): "y" })))
    });
    assert_eq!(ok(ModelView::new(&kdm_state).cells(&record)), object(json!({ nth(&two.fields, 0).as_str(): "y" })));
}

// ---------------------------------------------------------------------------
// Changes from another KDM state of the same session.

/// A KDM state with one base and one simple table.
fn shared() -> (KdmState, ObjectId, TableIds) {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let ids = simple_table(&mut kdm_state, &base, "T");
    (kdm_state, base, ids)
}

/// `edit` made on a fork of `kdm_state` (another KDM state of the document, as the editor's page or a
/// draft is) and imported into it, in order.
fn imported<R>(kdm_state: &mut KdmState, edit: impl FnOnce(&mut KdmState) -> R) -> R {
    let mut peer = ok(kdm_state.fork(ActorId::random()));
    let value = edit(&mut peer);
    let changes = peer.export_changes(&kdm_state.version()).unwrap_or_else(|err| panic!("the peer's export: {err}"));
    kdm_state.import_changes(&changes).unwrap_or_else(|err| panic!("the import of the peer's changes: {err}"));
    value
}

// ---------------------------------------------------------------------------
// Changes from another KDM state, repaired incrementally.

const NAMES: [&str; 4] = ["Status", "Owner", "Due", "Notes"];
const TYPES: [&str; 8] = ["text", "number", "checkbox", "formula", "linkToRecord", "linkToRecord", "linkToRecord", "linkToRecord"];
const OPS: [&str; 20] = [
    "create_field",
    "delete_field",
    "create_records",
    "delete_records",
    "set_cells",
    "move_records",
    "replace_links",
    "add_link",
    "set_view_width",
    "set_view_hidden",
    "create_view",
    "delete_view",
    "update_view",
    "update_table",
    "update_field",
    "move_fields",
    "create_table",
    "delete_table",
    "upsert_dashboard",
    "delete_dashboard",
];

fn pick<T: Clone>(rng: &mut Rng, items: &[T]) -> Option<T> {
    if items.is_empty() { None } else { items.get(rng.below(items.len())).cloned() }
}

fn some<T>(value: Option<T>) -> kition_table_file::Result<T> {
    value.ok_or(TableFileError::NotFound)
}

/// What one KDM state sees, read before a random operation.
struct Seen {
    tables: Vec<ObjectId>,
    table: Option<ObjectId>,
    fields: Vec<FieldData>,
    records: Vec<ObjectId>,
    all_records: Vec<ObjectId>,
    views: Vec<ObjectId>,
    dashboards: Vec<ObjectId>,
}

fn seen(kdm_state: &KdmState, rng: &mut Rng) -> Seen {
    let read = ModelView::new(kdm_state);
    let tables = ok(read.tables());
    // Mostly the first table, so KDM states edit the same objects.
    let table = if rng.below(4) == 0 { pick(rng, &tables) } else { tables.first().cloned() };
    let all_records = tables.iter().flat_map(|table| ok(read.record_ids(table))).collect();
    let (fields, records, views) = match &table {
        Some(table) => (ok(read.fields(table)), ok(read.record_ids(table)), ok(read.views(table)).into_iter().map(|view| view.id).collect()),
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    let dashboards = ok(read.dashboards()).into_iter().map(|data| data.id).collect();
    Seen { tables, table, fields, records, all_records, views, dashboards }
}

/// One random model operation on one KDM state; answers its kind when the model accepted it.
/// Operations the model refuses (deleting the primary field, ...) change nothing and are fine.
fn random_op(kdm_state: &mut KdmState, rng: &mut Rng, base: &ObjectId) -> Option<&'static str> {
    let seen = seen(kdm_state, rng);
    let kind = if seen.table.is_none() {
        16
    } else {
        match rng.below(26) {
            20..=22 => 4,
            23 | 24 => 2,
            25 => 6,
            other => other,
        }
    };
    let field_ids: Vec<ObjectId> = seen.fields.iter().map(|field| field.id.clone()).collect();
    let links: Vec<ObjectId> = seen.fields.iter().filter(|field| field.field_type == "linkToRecord").map(|field| field.id.clone()).collect();
    let value = json!(rng.below(100));
    let result = model::transact(kdm_state, &person(), |tx| -> kition_table_file::Result<()> {
        let table = seen.table.clone().unwrap_or_default();
        match kind {
            0 => {
                let ty = pick(rng, &TYPES).unwrap_or("text");
                let options = if ty == "linkToRecord" && rng.below(2) == 0 { json!({ "allowMultiple": false }) } else { Value::Null };
                let spec = FieldSpec { order: Some(rng.below(4) as i64), options, ..field(pick(rng, &NAMES).unwrap_or("Status"), ty) };
                model::create_field(tx, &table, &spec)?;
            }
            1 => {
                let primary = tx.get(&table, "primaryField")?;
                let others: Vec<ObjectId> = field_ids.iter().filter(|field| json!(field.as_str()) != primary).cloned().collect();
                model::delete_field(tx, &table, &some(pick(rng, &others))?)?;
            }
            2 => {
                let mut row = Map::new();
                if let Some(field) = pick(rng, &field_ids) {
                    row.insert(field.to_string(), value);
                }
                let at = match (pick(rng, &seen.records), rng.below(3)) {
                    (Some(record), 0) => Some(Anchor::Before(record)),
                    (Some(record), 1) => Some(Anchor::After(record)),
                    _ => None,
                };
                let rows = vec![row; 1 + rng.below(3)];
                model::create_records(tx, &table, at.as_ref(), &rows, 7, "user:rand")?;
            }
            3 => {
                let doomed: Vec<ObjectId> = (0..1 + rng.below(2)).filter_map(|_| pick(rng, &seen.records)).collect();
                if model::delete_records(tx, &table, &doomed)? == 0 {
                    return Err(TableFileError::NotFound);
                }
            }
            4 => {
                let record = some(pick(rng, &seen.records))?;
                let field = some(pick(rng, &field_ids))?;
                let value = if rng.below(5) == 0 { Value::Null } else { value };
                let mut cells = Map::new();
                cells.insert(field.to_string(), value);
                model::set_cells(tx, &table, &record, &cells)?;
            }
            5 => {
                let moved: Vec<ObjectId> = (0..1 + rng.below(3)).filter_map(|_| pick(rng, &seen.records)).collect();
                let before = if rng.below(3) == 0 { None } else { pick(rng, &seen.records) };
                model::move_records(tx, &table, &moved, before.as_ref())?;
            }
            6 => {
                let from = some(pick(rng, &seen.records))?;
                let field = some(pick(rng, &links))?;
                let targets: Vec<ObjectId> = (0..rng.below(3)).filter_map(|_| pick(rng, &seen.all_records)).collect();
                model::replace_links(tx, &from, &field, &targets)?;
            }
            7 => {
                let from = some(pick(rng, &seen.records))?;
                let field = some(pick(rng, &links))?;
                let to = some(pick(rng, &seen.all_records))?;
                model::add_link(tx, &from, &field, &to)?;
            }
            8 => {
                let view = some(pick(rng, &seen.views))?;
                let field = some(pick(rng, &field_ids))?;
                model::set_view_width(tx, &view, &field, 40 + rng.below(400) as i64)?;
            }
            9 => {
                let view = some(pick(rng, &seen.views))?;
                let field = some(pick(rng, &field_ids))?;
                model::set_view_hidden(tx, &view, &field, rng.below(2) == 0)?;
            }
            10 => {
                model::create_view(tx, &table, &view("V", "kanban"))?;
            }
            11 => model::delete_view(tx, &table, &some(pick(rng, &seen.views))?)?,
            12 => {
                let patch = ViewPatch {
                    title: Some(format!("View {}", rng.below(5))),
                    view_type: pick(rng, &VIEW_TYPES).map(str::to_owned),
                    config: Some(json!({ "sorts": [rng.below(3)] })),
                };
                model::update_view(tx, &some(pick(rng, &seen.views))?, &patch)?;
            }
            13 => {
                let primary = some(pick(rng, &field_ids))?;
                let patch = TablePatch { title: Some(format!("Table {}", rng.below(5))), ..TablePatch::default() };
                model::update_table(tx, &table, &patch, Some(&primary))?;
            }
            14 => {
                let field = some(pick(rng, &field_ids))?;
                let patch = match rng.below(3) {
                    0 => FieldPatch { field_type: pick(rng, &TYPES).map(str::to_owned), ..FieldPatch::default() },
                    1 => FieldPatch { is_primary: Some(true), ..FieldPatch::default() },
                    _ => FieldPatch {
                        title: Some(format!("Title {}", rng.below(5))),
                        options: Some(json!({ "choices": ["A", "B"] })),
                        ..FieldPatch::default()
                    },
                };
                model::update_field(tx, &field, &patch)?;
            }
            15 => {
                let moved = some(pick(rng, &field_ids))?;
                model::move_fields(tx, &table, &[moved], rng.below(4))?;
            }
            16 => {
                if seen.tables.len() >= 4 {
                    return Err(TableFileError::NotFound);
                }
                let spec = TableSpec {
                    fields: vec![FieldSpec { primary: true, ..field("Title", "text") }, field("Rel", "linkToRecord")],
                    ..TableSpec::default()
                };
                model::create_table(tx, base, &spec, Some(rng.below(3)))?;
            }
            17 => {
                if seen.tables.len() < 2 {
                    return Err(TableFileError::NotFound);
                }
                model::delete_table(tx, base, &some(pick(rng, &seen.tables))?)?;
            }
            18 => {
                let id = if rng.below(2) == 0 { pick(rng, &seen.dashboards) } else { None };
                let mut widgets = Map::new();
                for key in ["w1", "w2", "w3"] {
                    if rng.below(2) == 0 {
                        widgets.insert(key.into(), json!({ "id": key, "n": rng.below(9) }));
                    }
                }
                let config = json!({ "sourceTable": table.as_str(), "layout": [] });
                model::upsert_dashboard(tx, base, id.as_ref(), "D", config, &widgets)?;
            }
            _ => model::delete_dashboard(tx, base, &some(pick(rng, &seen.dashboards))?)?,
        }
        Ok(())
    });
    result.ok().and_then(|()| OPS.get(kind).copied())
}

/// The file changed outside and read again (`reconcile_reread`): what another program wrote, taken
/// in as one `import` change by object id, unrepaired. Here it gave one field of a table another
/// field's name, which no write of the model makes.
fn outside_write(kdm_state: &mut KdmState, rng: &mut Rng, base: &ObjectId) {
    // Lists keep the items of deleted objects until a repair drops them: only live ones.
    let live = |kdm_state: &KdmState, ids: Vec<ObjectId>| -> Vec<ObjectId> { ids.into_iter().filter(|id| kdm_state.exists(id)).collect() };
    let Some(table) = pick(rng, &live(kdm_state, ok(kdm_state.list(base, "tables")))) else { return };
    let fields = live(kdm_state, ok(kdm_state.list(&table, "fields")));
    let (Some(from), Some(to)) = (pick(rng, &fields), pick(rng, &fields)) else { return };
    if from == to {
        return;
    }
    let name = kdm_state.get(&from, "name").unwrap_or_else(|err| panic!("outside write, reading {from}: {err}"));
    kdm_state
        .transact(&Origin::new(OriginKind::Import, "file"), |tx| tx.set(&to, "name", name))
        .unwrap_or_else(|err| panic!("outside write, writing {to}: {err}"));
}

/// Random local writes, imports, merged drafts, outside writes of the file, undos, and redos on a
/// KDM state that stays repaired (as a `TableFile`'s KDM state does): after each, the incremental
/// repair writes exactly what a full pass writes on a copy of the same state, and the index it
/// carries stays usable. A draft (a fork made some steps before, as an agent's draft is) takes
/// random writes of its own and is merged in now and then; one the document refuses (both changed
/// one field) changes nothing.
fn run_incremental_matches_full(seed: u64, steps: usize) {
    let (mut target, base, ids) = shared();
    write(&mut target, |tx| model::create_field(tx, &ids.table, &field("Rel", "linkToRecord")));
    let mut rng = Rng::new(seed.wrapping_add(2000));
    let mut index = repair::RepairIndex::default();
    let mut repaired = 0;
    let mut draft = ok(target.fork(ActorId::random()));
    let mut draft_base = target.version();
    for step in 0..steps {
        let start = target.version();
        target.take_changed();
        let before = index.before(&target).unwrap_or_else(|err| panic!("seed {seed}, step {step} (index): {err}"));
        let kind = rng.below(9);
        let at = |what: &str| format!("seed {seed}, step {step} ({kind}, {what})");
        match kind {
            0..=2 => {
                random_op(&mut target, &mut rng, &base);
            }
            3 => {
                imported(&mut target, |peer| random_op(peer, &mut rng, &base));
            }
            4 => {
                random_op(&mut draft, &mut rng, &base);
                if rng.below(3) == 0 {
                    let changes = draft.export_changes(&draft_base).unwrap_or_else(|err| panic!("{}: {err}", at("draft export")));
                    // A refused merge (`stale`) changes nothing.
                    let _ = target.merge_changes(&changes, &person());
                    draft = target.fork(ActorId::random()).unwrap_or_else(|err| panic!("{}: {err}", at("fork")));
                    draft_base = target.version();
                }
            }
            5 => outside_write(&mut target, &mut rng, &base),
            6 | 7 => {
                target.undo().unwrap_or_else(|err| panic!("{}: {err}", at("undo")));
            }
            _ => {
                target.redo().unwrap_or_else(|err| panic!("{}: {err}", at("redo")));
            }
        }
        let changed = target.take_changed();
        // A copy of the state as it is, unrepaired.
        let mut full = target.fork(ActorId::random()).unwrap_or_else(|err| panic!("{}: {err}", at("copy")));
        let full_wrote = repair::run(&mut full, &changed).unwrap_or_else(|err| panic!("{}: {err}", at("full repair")));
        index.advance(&start, &target, &changed);
        let (wrote, _) =
            repair::run_since(&mut target, &changed, &before, &mut index).unwrap_or_else(|err| panic!("{}: {err}", at("incremental repair")));
        assert_eq!(wrote, full_wrote, "seed {seed}, step {step}: the incremental repair wrote as much as a full one");
        assert_eq!(ok(target.state_json()), ok(full.state_json()), "seed {seed}, step {step}: the incremental repair wrote what a full one wrote");
        if wrote {
            repaired += 1;
        }
    }
    assert!(repaired >= 5, "seed {seed}: only {repaired} steps needed a repair");
}

#[test]
fn incremental_repair_matches_a_full_pass_after_imports_merges_undo_and_outside_writes() {
    for seed in [31, 32, 33, 34, 41, 42, 43, 44] {
        run_incremental_matches_full(seed, 600);
    }
}

#[test]
fn incremental_repair_follows_a_field_turned_single_target() {
    let (mut target, _, ids) = shared();
    let link = write(&mut target, |tx| model::create_field(tx, &ids.table, &field("Owner", "linkToRecord")));
    let rows = records(&mut target, &ids.table, vec![json!({}), json!({}), json!({})]);
    write(&mut target, |tx| model::replace_links(tx, &nth(&rows, 0), &link, &[nth(&rows, 1), nth(&rows, 2)]));
    let mut index = repair::RepairIndex::default();
    let start = target.version();
    target.take_changed();
    let before = ok(index.before(&target));
    // Another KDM state makes the field single-target; this one only learns of the field's change.
    imported(&mut target, |peer| ok(peer.transact(&person(), |tx| tx.set(&link, "options", json!({ "allowMultiple": false })))));
    let changed = target.take_changed();
    assert!(changed.contains(&link));
    assert_eq!(target.objects_of_type("Link").len(), 2);
    index.advance(&start, &target, &changed);
    let (wrote, _) = ok(repair::run_since(&mut target, &changed, &before, &mut index));
    assert!(wrote);
    assert_eq!(target.objects_of_type("Link").len(), 1);
}

// ---------------------------------------------------------------------------
// Repair cost on a large table. Run with `cargo test --release -- --ignored repair_cost`.

#[test]
#[ignore = "timing; run in release"]
fn repair_cost_on_ten_thousand_records() {
    let (mut kdm_state, _, ids) = shared();
    let link = write(&mut kdm_state, |tx| model::create_field(tx, &ids.table, &field("Rel", "linkToRecord")));
    let name = nth(&ids.fields, 0);
    let rows: Vec<Map<String, Value>> = (0..10_000).map(|index| object(json!({ name.as_str(): format!("row {index}") }))).collect();
    let created = write(&mut kdm_state, |tx| model::create_records(tx, &ids.table, None, &rows, 1, ""));
    write(&mut kdm_state, |tx| {
        for pair in created.chunks(2).take(2_000) {
            if let [from, to] = pair {
                model::add_link(tx, from, &link, to)?;
            }
        }
        Ok(())
    });
    kdm_state.take_changed();
    imported(&mut kdm_state, |peer| {
        write(peer, |tx| model::set_cells(tx, &ids.table, &nth(&created, 5), &object(json!({ name.as_str(): "edited" }))))
    });
    let changed = kdm_state.take_changed();
    let started = std::time::Instant::now();
    let wrote = ok(repair::run(&mut kdm_state, &changed));
    println!("repair pass: {:?} (wrote {wrote})", started.elapsed());
    assert!(!wrote);
}

#[test]
fn making_a_field_primary_cannot_close_a_cycle_through_link_chips() {
    let mut kdm_state = new_kdm_state();
    let base = base_in(&mut kdm_state);
    let tasks = simple_table(&mut kdm_state, &base, "Tasks");
    let people = simple_table(&mut kdm_state, &base, "People");
    write(&mut kdm_state, |tx| {
        model::create_field(tx, &tasks.table, &with_options("Owner", "linkToRecord", json!({ "targetTable": people.table.as_str() })))
    });
    write(&mut kdm_state, |tx| {
        model::create_field(tx, &people.table, &with_options("Assigned", "linkToRecord", json!({ "targetTable": tasks.table.as_str() })))
    });
    // Each table gets a formula reading its link chips, which show the other table's primary field.
    let task_label =
        write(&mut kdm_state, |tx| model::create_field(tx, &tasks.table, &FieldSpec { formula: "{owner}".into(), ..field("Label", "formula") }));
    let person_label =
        write(&mut kdm_state, |tx| model::create_field(tx, &people.table, &FieldSpec { formula: "{assigned}".into(), ..field("Label", "formula") }));
    let make_primary = |kdm_state: &mut KdmState, field: &ObjectId| {
        model::transact(kdm_state, &person(), |tx| {
            model::update_field(tx, field, &FieldPatch { is_primary: Some(true), ..FieldPatch::default() }).map(|()| field.clone())
        })
    };
    assert!(make_primary(&mut kdm_state, &task_label).is_ok(), "one primary formula alone is no cycle");
    assert!(circular(make_primary(&mut kdm_state, &person_label)), "the second closes Label -> chips -> Label");
}
