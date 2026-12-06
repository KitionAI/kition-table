//! `Index::build` against the relational projection: for the same replica, the index must hold
//! exactly what a rebuild of the projection into an empty file holds (`index::dump` against
//! `index::sql_dump`, line for line): ids, rows, order, record values (derived ones included),
//! links, and the field dependency graph.

use kition_kdm::testing::Rng;
use kition_kdm::{ActorId, DocId, ObjectId, Origin, Replica, Tx};
use kition_table_file::index::{self, Index};
use kition_table_file::kdm::model::{self, Anchor, BaseSpec};
use kition_table_file::kdm::read::ModelView;
use kition_table_file::kdm::schema;
use kition_table_file::{CellEdit, CreateOptions, FieldSpec, TableFile, TableOp, TablePatch, TableSpec, ViewSpec};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn nth<T: Clone>(items: &[T], index: usize) -> T {
    items.get(index).cloned().unwrap_or_else(|| panic!("no item {index}"))
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn new_replica(actor: u64) -> Replica {
    ok(Replica::create(schema(), DocId::new(), ok(ActorId::from_u64(actor))))
}

fn write<R>(replica: &mut Replica, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<R>) -> R {
    ok(model::transact(replica, &Origin::person("user:test"), f))
}

fn try_write(replica: &mut Replica, f: impl FnOnce(&mut Tx<'_>) -> kition_table_file::Result<()>) -> bool {
    model::transact(replica, &Origin::person("user:test"), f).is_ok()
}

/// Writes options as they are, without the model's checks: merges can leave what the model
/// refuses (a lookup of itself, a cycle).
fn force_options(replica: &mut Replica, field: &ObjectId, options: Value) {
    write(replica, |tx| tx.set(field, "options", options).map_err(kition_table_file::TableFileError::from));
}

fn field(title: &str, field_type: &str) -> FieldSpec {
    FieldSpec { title: title.into(), field_type: field_type.into(), ..FieldSpec::default() }
}

fn primary(title: &str) -> FieldSpec {
    FieldSpec { primary: true, ..field(title, "text") }
}

fn table_spec(title: &str, fields: Vec<FieldSpec>) -> TableSpec {
    TableSpec { name: title.into(), title: title.into(), fields, ..TableSpec::default() }
}

/// Fails with the first line where the index and the projection differ.
fn assert_agrees(replica: &Replica, context: &str) -> Index {
    let built = ok(Index::build(replica));
    let indexed = index::dump(&built);
    let projected = ok(index::sql_dump(replica));
    if indexed != projected {
        let mismatch =
            indexed.lines().zip(projected.lines()).position(|(a, b)| a != b).unwrap_or(indexed.lines().count().min(projected.lines().count()));
        panic!(
            "{context}: the index differs from the projection at line {mismatch}\n index: {:?}\n  sql: {:?}\n\nindex dump:\n{indexed}\nsql dump:\n{projected}",
            indexed.lines().nth(mismatch),
            projected.lines().nth(mismatch),
        );
    }
    built
}

/// People, Tasks and Projects with every kind of derived value, choices, long texts, moves,
/// deletes, a single-target link, a whole-record rollup, a formula read before the value it
/// reads, and a `(record, field)` cycle a merge could leave.
fn rich() -> Replica {
    let mut replica = new_replica(1);
    let base = write(&mut replica, |tx| model::create_base(tx, &BaseSpec { title: "Rich".into(), ..BaseSpec::default() }));
    let people = write(&mut replica, |tx| {
        model::create_table(
            tx,
            &base,
            &table_spec(
                "People",
                vec![
                    primary("Name"),
                    field("Age", "number"),
                    FieldSpec { options: json!({ "choices": ["Red", { "name": "Blue", "color": "blue" }] }), ..field("Team", "single_select") },
                    field("Bio", "long_text"),
                    FieldSpec { options: json!({ "choices": ["a", "b", "c"] }), ..field("Tags", "multi_select") },
                    field("Active", "checkbox"),
                ],
            ),
            None,
        )
    });
    let scratch = write(&mut replica, |tx| model::create_table(tx, &base, &table_spec("Scratch", vec![primary("Name")]), None));
    let tasks = write(&mut replica, |tx| {
        model::create_table(tx, &base, &table_spec("Tasks", vec![primary("Title"), field("Points", "number"), field("Notes", "text")]), None)
    });
    let projects = write(&mut replica, |tx| model::create_table(tx, &base, &table_spec("Projects", vec![primary("Name")]), None));
    let [name, age, team, bio, tags, active] = [0, 1, 2, 3, 4, 5].map(|at| nth(&people.fields, at));
    let [title, points, notes] = [0, 1, 2].map(|at| nth(&tasks.fields, at));
    let project_name = nth(&projects.fields, 0);

    let owner = write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "target_table": people.table.as_str() }), ..field("Owner", "link_to_record") },
        )
    });
    let reviewer = write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "target_table": people.table.as_str(), "allow_multiple": false }), ..field("Reviewer", "link_to_record") },
        )
    });
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "link_field": owner.as_str(), "target_field": name.as_str() }), ..field("Owner name", "lookup") },
        )
    });
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec {
                options: json!({ "link_field": owner.as_str(), "target_field": team.as_str(), "multi_value_mode": "concat" }),
                ..field("Owner team", "lookup")
            },
        )
    });
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec {
                options: json!({ "link_field": owner.as_str(), "target_field": age.as_str(), "aggregation": "sum" }),
                ..field("Owner ages", "rollup")
            },
        )
    });
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { options: json!({ "link_field": owner.as_str(), "aggregation": "count" }), ..field("Owner count", "rollup") },
        )
    });
    write(&mut replica, |tx| model::create_field(tx, &tasks.table, &FieldSpec { formula: "{points} * 2".into(), ..field("Score", "formula") }));
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &tasks.table,
            &FieldSpec { formula: "concat('by ', {owner_name})".into(), order: Some(1), ..field("Byline", "formula") },
        )
    });
    write(&mut replica, |tx| model::create_field(tx, &tasks.table, &FieldSpec { formula: "1 +".into(), ..field("Broken", "formula") }));
    let code = write(&mut replica, |tx| model::create_field(tx, &tasks.table, &field("Code", "text")));

    let parent = write(&mut replica, |tx| {
        model::create_field(
            tx,
            &projects.table,
            &FieldSpec { options: json!({ "target_table": projects.table.as_str() }), ..field("Parent", "link_to_record") },
        )
    });
    write(&mut replica, |tx| {
        model::create_field(
            tx,
            &projects.table,
            &FieldSpec { options: json!({ "link_field": parent.as_str(), "target_field": project_name.as_str() }), ..field("Parent name", "lookup") },
        )
    });
    let chain = write(&mut replica, |tx| {
        model::create_field(
            tx,
            &projects.table,
            &FieldSpec { options: json!({ "link_field": parent.as_str(), "target_field": project_name.as_str() }), ..field("Chain", "lookup") },
        )
    });
    // A lookup of itself through records linking to each other: a cycle only a merge makes.
    force_options(&mut replica, &chain, json!({ "link_field": parent.as_str(), "target_field": chain.as_str() }));
    write(&mut replica, |tx| {
        model::create_field(tx, &projects.table, &FieldSpec { formula: "concat({name}, '/', {chain})".into(), ..field("Path", "formula") })
    });

    let folks = write(&mut replica, |tx| {
        model::create_records(
            tx,
            &people.table,
            None,
            &[
                object(
                    json!({ name.as_str(): "Alice", age.as_str(): 31, team.as_str(): "Red", bio.as_str(): "Writes.\nA lot.", tags.as_str(): ["a", "c"], active.as_str(): true }),
                ),
                object(json!({ name.as_str(): "Bob", age.as_str(): 42.5, team.as_str(): "Blue", tags.as_str(): ["b"] })),
                object(json!({ name.as_str(): "Carol", age.as_str(): 7 })),
                object(json!({ name.as_str(): "Dan" })),
            ],
            1_000,
            "user:a",
        )
    });
    let [alice, bob, carol, dan] = [0, 1, 2, 3].map(|at| nth(&folks, at));
    let work = write(&mut replica, |tx| {
        model::create_records(
            tx,
            &tasks.table,
            None,
            &[
                object(json!({ title.as_str(): "Write", points.as_str(): 3, notes.as_str(): "n1", code.as_str(): "W" })),
                object(json!({ title.as_str(): "Review", points.as_str(): 1.5 })),
                object(json!({ title.as_str(): "Ship" })),
            ],
            2_000,
            "user:b",
        )
    });
    let [write_task, review_task, ship_task] = [0, 1, 2].map(|at| nth(&work, at));
    let later = write(&mut replica, |tx| {
        model::create_records(tx, &tasks.table, Some(&Anchor::Before(review_task.clone())), &[object(json!({ title.as_str(): "Plan" }))], 2_500, "")
    });
    let plan = nth(&later, 0);
    write(&mut replica, |tx| model::replace_links(tx, &write_task, &owner, &[alice.clone(), bob.clone()]));
    write(&mut replica, |tx| model::replace_links(tx, &review_task, &owner, &[carol.clone(), alice.clone(), dan.clone()]));
    write(&mut replica, |tx| model::replace_links(tx, &plan, &owner, std::slice::from_ref(&bob)));
    write(&mut replica, |tx| model::replace_links(tx, &review_task, &reviewer, std::slice::from_ref(&alice)));
    // A merge can leave a single-target field with two links: the lowest id counts.
    write(&mut replica, |tx| model::add_link(tx, &review_task, &reviewer, &bob).map(|_| ()));

    let p = write(&mut replica, |tx| {
        let rows: Vec<Map<String, Value>> = ["Root", "Leaf", "Ping", "Pong"].iter().map(|n| object(json!({ project_name.as_str(): n }))).collect();
        model::create_records(tx, &projects.table, None, &rows, 3_000, "")
    });
    let [root, leaf, ping, pong] = [0, 1, 2, 3].map(|at| nth(&p, at));
    write(&mut replica, |tx| model::replace_links(tx, &leaf, &parent, std::slice::from_ref(&root)));
    write(&mut replica, |tx| model::replace_links(tx, &ping, &parent, std::slice::from_ref(&pong)));
    write(&mut replica, |tx| model::replace_links(tx, &pong, &parent, std::slice::from_ref(&ping)));
    write(&mut replica, |tx| model::replace_links(tx, &root, &parent, std::slice::from_ref(&root)));

    // Edits after the fact: moves, a deleted field with values, a deleted record others link to,
    // a deleted table, views, a new primary field, a renamed choice.
    write(&mut replica, |tx| model::move_records(tx, &tasks.table, std::slice::from_ref(&ship_task), Some(&write_task)));
    write(&mut replica, |tx| model::move_fields(tx, &tasks.table, std::slice::from_ref(&points), 0));
    write(&mut replica, |tx| model::delete_field(tx, &tasks.table, &notes));
    write(&mut replica, |tx| model::delete_records(tx, &people.table, std::slice::from_ref(&dan)).map(|_| ()));
    write(&mut replica, |tx| model::delete_table(tx, &base, &scratch.table));
    let board = write(&mut replica, |tx| {
        model::create_view(tx, &tasks.table, &ViewSpec { title: "Board".into(), view_type: "kanban".into(), ..ViewSpec::default() })
    });
    let extra = write(&mut replica, |tx| model::create_view(tx, &tasks.table, &ViewSpec { title: "Extra".into(), ..ViewSpec::default() }));
    write(&mut replica, |tx| model::set_view_width(tx, &board, &title, 300));
    write(&mut replica, |tx| model::set_view_hidden(tx, &board, &code, true));
    write(&mut replica, |tx| model::delete_view(tx, &tasks.table, &extra));
    write(&mut replica, |tx| model::update_table(tx, &tasks.table, &TablePatch::default(), Some(&code)));
    write(&mut replica, |tx| model::set_cells(tx, &people.table, &carol, &object(json!({ team.as_str(): "Blue", bio.as_str(): "Hi" }))));
    replica
}

#[test]
fn the_index_of_a_rich_document_is_its_projection() {
    let replica = rich();
    let built = assert_agrees(&replica, "rich document");

    // Spot checks that the dump compares what it should.
    let view = ModelView::new(&replica);
    let tables = ok(view.tables());
    let tasks = nth(&tables, 1);
    let tasks_id = built.table_ids().id(&tasks).unwrap_or_else(|| panic!("tasks has no id"));
    let titles: Vec<String> = built
        .records(tasks_id)
        .map(|record| {
            ok(serde_json::from_str::<Map<String, Value>>(&record.values)).get("title").and_then(Value::as_str).unwrap_or_default().to_owned()
        })
        .collect();
    assert_eq!(titles, ["Ship", "Write", "Plan", "Review"]);
    let review = built.records(tasks_id).nth(3).unwrap_or_else(|| panic!("no review"));
    let values: Map<String, Value> = ok(serde_json::from_str(&review.values));
    assert_eq!(values.get("owner_name"), Some(&json!(["Carol", "Alice"])));
    assert_eq!(values.get("owner_count"), Some(&json!(2)));
    assert_eq!(values.get("reviewer").and_then(Value::as_array).map(Vec::len), Some(1));
    assert_eq!(built.tables().count(), 3);
}

#[test]
fn an_empty_document_and_a_blank_base_agree() {
    assert_agrees(&new_replica(1), "no base");
    let mut replica = new_replica(1);
    write(&mut replica, |tx| model::create_base(tx, &BaseSpec::default()));
    assert_agrees(&replica, "blank base");
    let base = ok(ModelView::new(&replica).base().ok_or("no base"));
    write(&mut replica, |tx| model::create_table(tx, &base, &table_spec("Only", Vec::new()), None));
    assert_agrees(&replica, "one default table");
}

#[test]
fn a_record_two_tables_list_ends_in_the_later_one() {
    let mut replica = rich();
    let (projects, alice) = {
        let view = ModelView::new(&replica);
        let tables = ok(view.tables());
        (nth(&tables, 2), nth(&ok(view.record_ids(&nth(&tables, 0))), 0))
    };
    // What a merge of two replicas moving one record can leave.
    write(&mut replica, |tx| tx.list_insert(&projects, "records", 1, &alice).map_err(kition_table_file::TableFileError::from));
    assert_agrees(&replica, "record in two tables");
}

#[test]
fn a_document_written_through_the_file_agrees() {
    let dir = tempfile::tempdir().unwrap_or_else(|err| panic!("{err}"));
    let mut file = ok(TableFile::create(&dir.path().join("t.ktable"), &CreateOptions { title: "T".into(), ..CreateOptions::default() }));
    let people = ok(file.create_table(&table_spec("People", vec![primary("Name"), field("Age", "number")])));
    let tasks = ok(file.create_table(&table_spec("Tasks", vec![primary("Title")])));
    let owner = ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "target_table_id": people.id }), ..field("Owner", "link_to_record") }));
    let name = ok(file.list_fields(people.id)).first().map(|f| f.id).unwrap_or_default();
    ok(file.create_field(tasks.id, &FieldSpec { options: json!({ "link_field_id": owner.id, "target_field_id": name }), ..field("Who", "lookup") }));
    let (folks, _) = ok(file.transact(&[TableOp::RecordsCreate {
        table_id: people.id,
        at: None,
        records: vec![object(json!({ "name": "Ann", "age": 3 })), object(json!({ "name": "Ben" }))],
    }]));
    let (work, _) = ok(file.transact(&[TableOp::RecordsCreate { table_id: tasks.id, at: None, records: vec![object(json!({ "title": "Go" }))] }]));
    let task = ok(file.list_records(tasks.id)).into_iter().find(|record| work.contains(&record.row_key)).map(|record| record.id).unwrap_or_default();
    ok(file.replace_record_links(tasks.id, task, owner.id, &folks));
    ok(file.transact(&[TableOp::CellsSet {
        table_id: people.id,
        records: vec![CellEdit { row_key: nth(&folks, 0), values: object(json!({ "name": "Anna" })) }],
    }]));
    assert_agrees(file.replica(), "file document");
}

/// Random edits of two linked tables, with derived fields whose options a merge may have left
/// circular; the index agrees with the projection after every few steps.
#[test]
fn random_documents_agree() {
    for seed in 1..=4 {
        run_random(seed, 30);
    }
}

fn run_random(seed: u64, steps: usize) {
    let mut rng = Rng::new(seed);
    let mut replica = new_replica(seed);
    let base = write(&mut replica, |tx| model::create_base(tx, &BaseSpec::default()));
    let a = write(&mut replica, |tx| model::create_table(tx, &base, &table_spec("A", vec![primary("Name"), field("Num", "number")]), None));
    let b = write(&mut replica, |tx| model::create_table(tx, &base, &table_spec("B", vec![primary("Name"), field("Num", "number")]), None));
    let link = |replica: &mut Replica, table: &ObjectId, title: &str, target: &ObjectId| {
        write(replica, |tx| {
            model::create_field(tx, table, &FieldSpec { options: json!({ "target_table": target.as_str() }), ..field(title, "link_to_record") })
        })
    };
    let a_to_b = link(&mut replica, &a.table, "To B", &b.table);
    let b_to_a = link(&mut replica, &b.table, "To A", &a.table);
    let a_self = link(&mut replica, &a.table, "Self", &a.table);
    let tables = [a.table.clone(), b.table.clone()];
    for ids in [&a, &b] {
        let name = nth(&ids.fields, 0);
        let rows: Vec<Map<String, Value>> = (0..3).map(|i| object(json!({ name.as_str(): format!("r{i}") }))).collect();
        write(&mut replica, |tx| model::create_records(tx, &ids.table, None, &rows, 1, "").map(|_| ()));
    }
    for step in 0..steps {
        let table_index = rng.below(2);
        let table = nth(&tables, table_index);
        let other = nth(&tables, 1 - table_index);
        let (fields, other_fields, records, other_records) = {
            let view = ModelView::new(&replica);
            (ok(view.fields(&table)), ok(view.fields(&other)), ok(view.record_ids(&table)), ok(view.record_ids(&other)))
        };
        let links: Vec<(ObjectId, ObjectId)> = if table == a.table {
            vec![(a_self.clone(), a.table.clone()), (a_to_b.clone(), b.table.clone())]
        } else {
            vec![(b_to_a.clone(), a.table.clone())]
        };
        let pick =
            |rng: &mut Rng, fields: &[kition_table_file::kdm::read::FieldData]| fields.get(rng.below(fields.len().max(1))).map(|f| f.id.clone());
        match rng.below(12) {
            0..=2 if fields.len() < 10 => {
                let (link, target_table) = nth(&links, rng.below(links.len()));
                let targets = if target_table == table { fields.clone() } else { other_fields.clone() };
                let title = format!("D{step}");
                match rng.below(3) {
                    0 => {
                        let id = write(&mut replica, |tx| model::create_field(tx, &table, &field(&title, "lookup")));
                        force_options(
                            &mut replica,
                            &id,
                            json!({ "link_field": link.as_str(), "target_field": pick(&mut rng, &targets).map(|f| f.to_string()) }),
                        );
                    }
                    1 => {
                        let id = write(&mut replica, |tx| model::create_field(tx, &table, &field(&title, "rollup")));
                        let aggregation = nth(&["sum", "count", "concat", "max", "avg"], rng.below(5));
                        let options = match pick(&mut rng, &targets).filter(|_| rng.below(4) != 0) {
                            Some(target) => json!({ "link_field": link.as_str(), "target_field": target.as_str(), "aggregation": aggregation }),
                            None => json!({ "link_field": link.as_str(), "aggregation": aggregation }),
                        };
                        force_options(&mut replica, &id, options);
                    }
                    _ => {
                        let names: Vec<String> = fields.iter().map(|f| f.name.clone()).chain([format!("d{step}")]).collect();
                        let formula =
                            format!("concat({{{}}}, '+', {{{}}})", nth(&names, rng.below(names.len())), nth(&names, rng.below(names.len())));
                        let order = Some(1 + i64::try_from(rng.below(3)).unwrap_or_default());
                        // A formula naming itself is refused, as a person's edit would be.
                        try_write(&mut replica, |tx| {
                            model::create_field(tx, &table, &FieldSpec { formula, order, ..field(&title, "formula") }).map(|_| ())
                        });
                    }
                }
            }
            3 | 4 if !records.is_empty() => {
                let record = nth(&records, rng.below(records.len()));
                let cell = nth(&fields, rng.below(2.min(fields.len())));
                let value = if cell.field_type == "number" { json!(rng.below(9)) } else { json!(format!("v{}", rng.below(5))) };
                write(&mut replica, |tx| model::set_cells(tx, &table, &record, &object(json!({ cell.id.as_str(): value }))));
            }
            5 | 6 if !records.is_empty() => {
                let (link, target_table) = nth(&links, rng.below(links.len()));
                let pool = if target_table == table { &records } else { &other_records };
                let record = nth(&records, rng.below(records.len()));
                let targets: Vec<ObjectId> = pool.iter().filter(|_| rng.below(2) == 0).cloned().collect();
                write(&mut replica, |tx| model::replace_links(tx, &record, &link, &targets));
            }
            7 if records.len() < 8 => {
                let name = nth(&fields, 0);
                let at = records.first().filter(|_| rng.below(2) == 0).map(|first| Anchor::Before(first.clone()));
                let rows = [object(json!({ name.id.as_str(): format!("n{step}") }))];
                write(&mut replica, |tx| model::create_records(tx, &table, at.as_ref(), &rows, 5, "").map(|_| ()));
            }
            8 if records.len() > 1 => {
                let record = nth(&records, rng.below(records.len()));
                write(&mut replica, |tx| model::delete_records(tx, &table, &[record]).map(|_| ()));
            }
            9 if records.len() > 1 => {
                let record = nth(&records, rng.below(records.len()));
                write(&mut replica, |tx| model::move_records(tx, &table, &[record], None));
            }
            10 if fields.len() > 4 => {
                let victim = nth(&fields, 2 + rng.below(fields.len() - 2));
                // Link fields stay: the sequence reads through them.
                if victim.field_type != "link_to_record" {
                    try_write(&mut replica, |tx| model::delete_field(tx, &table, &victim.id));
                }
            }
            _ => {
                if let Some(target) = fields.get(rng.below(fields.len().max(1))).filter(|f| f.field_type == "text" || f.field_type == "number") {
                    let target = target.id.clone();
                    try_write(&mut replica, |tx| model::update_table(tx, &table, &TablePatch::default(), Some(&target)));
                }
            }
        }
        if step % 5 == 4 || step + 1 == steps {
            assert_agrees(&replica, &format!("seed {seed} step {step}"));
        }
    }
}
