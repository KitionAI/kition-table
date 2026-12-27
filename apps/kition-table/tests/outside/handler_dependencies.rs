use super::*;

fn table(f: &Fixture) -> Value {
    f.disk().inspect().unwrap()["tables"][0]["id"].bare().clone()
}
fn field(f: &Fixture, name: &str) -> Value {
    let doc = f.disk();
    json!(doc.file().kdm_state().objects_of_type("Field").iter().find(|id| doc.file().kdm_state().get(id, "name").unwrap() == name).unwrap().as_str())
}
fn row(f: &Fixture, id: i64) -> Value {
    json!(f.disk().file().get_record(1, id).unwrap().row_key)
}

#[tokio::test]
async fn a_link_value_by_record_integer_is_refused_naming_record_ids() {
    // A link's value is its records' ids (`record:…`). The integer's window (an insertion above
    // record 2 refuses `relocated`) is the editor's own path: bindings/wasm/tests/editor_windows.rs,
    // a_link_value_by_integer_holds_its_records_place.
    for before in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
        let (table, record, anchor) = (table(&f), row(&f, 1), row(&f, if before { 1 } else { 3 }));
        let basis = f.basis().await;
        f.colleague("edit.transact", json!({"ops":[{"op":"records.create","tableId":1,"at":{"before":anchor},"records":[{"title":"Theirs"}]}]}));
        closed(&f, basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"friends":[2]}}), "record.set {records: [{id, values}]}")
            .await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn named_fields_moved_out_hold_their_previous_owner() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Second"}));
        let source = field(&f, if related { "notes" } else { "status" });
        let doc = f.disk();
        let second = doc.inspect().unwrap()["tables"][1]["id"].bare().clone();
        let first = table(&f);
        let listing = doc.file().kdm_state().list(&kition_kit::kdm::ObjectId::from_string(first.as_str().unwrap()), "fields").unwrap();
        let index = listing.iter().position(|id| Some(id.as_str()) == source.as_str()).unwrap();
        let basis = f.basis().await;
        f.colleague_model(json!([
            {"op":"list.remove","target":first,"field":"fields","index":index},
            {"op":"list.insert","target":second,"field":"fields","index":1,"item":source}
        ]));
        let answer = f.write(basis, "record.set", json!({"tableId":first,"recordId":row(&f,1),"values":{"notes":"Mine"}})).await;
        if related {
            conflict(answer, "relocated");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn replacing_link_cells_holds_membership_but_not_other_cells() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
        let target = row(&f, 2);
        f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"friends":[target]}}));
        let (table, record) = (table(&f), row(&f, 1));
        let basis = f.basis().await;
        if related {
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"friends":[row(&f, 3)]}}));
        } else {
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"notes":"Theirs"}}));
        }
        let answer = f.write(basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"friends":[target]}})).await;
        if related {
            conflict(answer, "relocated");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn symmetric_link_writes_hold_the_partner_membership() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
        f.colleague(
            "field.add",
            json!({"tableId":1,"name":"back","kind":"linkToRecord","options":{"targetTable":1,"symmetricField":4,"allowMultiple":false}}),
        );
        let (table, record, target) = (table(&f), row(&f, 1), row(&f, 2));
        let basis = f.basis().await;
        if related {
            f.colleague("record.set", json!({"tableId":1,"recordId":3,"values":{"friends":[target]}}));
        } else {
            f.colleague("record.set", json!({"tableId":1,"recordId":2,"values":{"notes":"Theirs"}}));
        }
        let answer = f.write(basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"friends":[target]}})).await;
        if related {
            conflict(answer, "relocated");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn an_ai_answer_is_refused_naming_record_set() {
    // `ai.apply` is the editor's; an agent writes a field's value with record.set. That the
    // editor's answer rests on its source cell (a change of it refuses `changed`) is the editor's
    // own path: bindings/wasm/tests/declarations_independent.rs, every_write_rests_on_what_its_handler_reads
    // (the ai.apply row); what it writes: bindings/wasm/src/engine_tests.rs.
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague(
            "field.add",
            json!({"tableId":1,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"title"}}}),
        );
        let (table, record, output) = (table(&f), row(&f, 1), field(&f, "summary"));
        let basis = f.basis().await;
        f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{if related {"title"} else {"notes"}:"Theirs"}}));
        closed(
            &f,
            basis,
            "ai.apply",
            json!({"tableId":table,"fieldId":output,"recordId":record,"results":[{"recordId":record,"text":"Generated from One"}]}),
            "record.set {records: [{id, values}]}",
        )
        .await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn formula_creation_holds_its_named_schema_sources() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let table = table(&f);
        let basis = f.basis().await;
        f.colleague("field.set", json!({"tableId":1,"fieldId":if related {3} else {2},"kind":"text"}));
        let answer = f.write(basis, "field.add", json!({"tableId":table,"name":"formula","kind":"formula","formula":"{notes}"})).await;
        // A formula names its sources by name; their type is read only by the cycle check; the
        // source's type change is unrelated.
        answer.unwrap();
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn named_schema_sources_refuse_rename_and_deletion_only_in_their_scope() {
    let mut mismatches = Vec::new();
    for delete in [true, false] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let table = table(&f);
            let source = field(&f, if related { "notes" } else { "status" });
            let basis = f.basis().await;
            if delete {
                f.colleague("field.delete", json!({"tableId":1,"fieldId":if related {3} else {2}}));
            } else {
                f.colleague_model(json!([{"op":"set","target":source,"field":"name","value":"renamed"}]));
            }
            let before = f.bytes();
            let answer = f.write(basis, "field.add", json!({"tableId":table,"name":"computed","kind":"formula","formula":"{notes}"})).await;
            if related {
                let reason = if delete { "deleted" } else { "relocated" };
                match answer {
                    Ok(_) => mismatches.push(format!("delete={delete}, related={related}: applied wrongly")),
                    Err(error) => {
                        assert_eq!(before, f.bytes());
                        if !error["conflicts"].as_array().is_some_and(|items| items.iter().any(|item| item["reason"] == reason)) {
                            mismatches.push(format!("delete={delete}: expected {reason}: {error}"));
                        }
                    }
                }
            } else if let Err(error) = answer {
                mismatches.push(format!("delete={delete}, unrelated: {error}"));
            }
            f.kits.shutdown().await;
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[tokio::test]
async fn combined_name_and_order_holds_the_name_even_when_it_disappears() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let source = field(&f, if related { "notes" } else { "status" });
        let basis = f.basis().await;
        f.colleague_model(json!([{"op":"set","target":source,"field":"name","value":"renamed"}]));
        let answer = f.write(basis, "record.set", json!({"tableId":1,"recordId":1,"order":2,"values":{"notes":"Mine"}})).await;
        if related {
            assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn duplicate_field_reads_settings_and_does_not_copy_cell_values() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let (table, source) = (table(&f), field(&f, "notes"));
        let basis = f.basis().await;
        if related {
            f.colleague("field.set", json!({"tableId":1,"fieldId":3,"title":"Theirs"}));
        } else {
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"notes":"Theirs"}}));
        }
        let answer = f.write(basis, "field.duplicate", json!({"tableId":table,"fieldId":source})).await;
        if related {
            conflict(answer, "changed");
        } else {
            answer.unwrap();
            assert!(f.disk().file().get_record(1, 1).unwrap().values.get("notes_copy").is_none_or(Value::is_null));
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn a_widget_naming_fields_by_name_or_integer_is_refused_naming_the_dashboard_form() {
    // An agent writes a dashboard with dashboard.add / dashboard.set {id, …}, a widget's field by
    // id (`query.field`). What a widget's field by name or by integer rests on is the editor's own
    // path: bindings/wasm/tests/declarations_independent.rs, every_write_rests_on_what_its_handler_reads
    // (the dashboard.set rows with `query.fieldId` and `query.fieldName`).
    for by_name in [true, false] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let basis = f.basis().await;
            f.colleague("field.set", json!({"tableId":1,"fieldId":if related {3} else {2},"kind":"text"}));
            let query = if by_name { json!({"fieldName":"notes"}) } else { json!({"fieldId":3}) };
            closed(
                &f,
                basis,
                "dashboard.set",
                json!({"dashboardId":"report","title":"Report","sourceTable":1,"widgets":[{"id":"w","kind":"metric","query":query}]}),
                "dashboard.add {title, …}",
            )
            .await;
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn view_config_names_hold_the_field_definition() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let (table, view) = (table(&f), f.disk().inspect().unwrap()["tables"][0]["views"][0]["id"].bare().clone());
        let basis = f.basis().await;
        f.colleague("field.set", json!({"tableId":1,"fieldId":if related {3} else {2},"kind":"text"}));
        let answer = f
            .write(basis, "tableView.set", json!({"tableId":table,"viewId":view,"config":{"sorts":[{"fieldName":"notes","direction":"ascending"}]}}))
            .await;
        // A view config is stored as given: a field it names by name is a name's membership; the
        // source's type change is unrelated.
        answer.unwrap();
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn link_targets_exist_for_scalar_and_array_cells() {
    for array in [true, false] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
            let (table, record, target) = (table(&f), row(&f, 1), row(&f, 2));
            let basis = f.basis().await;
            if related {
                f.colleague("record.delete", json!({"tableId":1,"recordId":2}));
            } else {
                f.colleague("record.set", json!({"tableId":1,"recordId":2,"values":{"notes":"Theirs"}}));
            }
            let value = if array { json!([target]) } else { target };
            let answer = f.write(basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"friends":value}})).await;
            if related {
                conflict(answer, "deleted");
            } else {
                answer.unwrap();
            }
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn an_ai_answer_on_a_computed_source_is_refused_naming_record_set() {
    // `ai.apply` is the editor's; an agent writes a field's value with record.set. That the
    // editor's answer rests on a formula, lookup or rollup source's inputs (a change of them
    // refuses `changed`) is the editor's own path: bindings/wasm/tests/ai_sources.rs.
    for source_type in ["formula", "lookup", "rollup"] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"friends":[row(&f,2)]}}));
            f.colleague("field.add", json!({"tableId":1,"name":"input","kind":source_type,"formula":"{notes}","options":{"linkField":4,"targetField":3,"aggregation":"concatenate"}}));
            f.colleague(
                "field.add",
                json!({"tableId":1,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"input"}}}),
            );
            let (table, record, output) = (table(&f), row(&f, 1), field(&f, "summary"));
            let basis = f.basis().await;
            f.colleague(
                "record.set",
                json!({"tableId":1,"recordId":if source_type == "formula" {1} else {2},"values":{if related {"notes"} else {"title"}:"Theirs"}}),
            );
            closed(
                &f,
                basis,
                "ai.apply",
                json!({"tableId":table,"fieldId":output,"recordId":record,"results":[{"recordId":record,"text":"Generated"}]}),
                "record.set {records: [{id, values}]}",
            )
            .await;
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn an_ai_answer_on_a_whole_record_rollup_is_refused_naming_record_set() {
    // `ai.apply` is the editor's; an agent writes a field's value with record.set. That the
    // editor's answer on a whole-record rollup rests on the linked records' values is the
    // editor's own path: bindings/wasm/tests/ai_sources.rs.
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Other","fields":[{"name":"title","kind":"text","primary":true},{"name":"notes","kind":"text"}]}));
        f.colleague("record.add", json!({"tableId":2,"values":{"title":"Target","notes":"N"}}));
        let target = f.disk().file().list_records(2).unwrap().remove(0);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":2}}));
        let link = f.disk().file().list_fields(1).unwrap().into_iter().find(|field| field.name == "friends").unwrap().id;
        f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"friends":[target.row_key]}}));
        f.colleague("field.add", json!({"tableId":1,"name":"input","kind":"rollup","options":{"linkField":link,"aggregation":"concatenate"}}));
        f.colleague(
            "field.add",
            json!({"tableId":1,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"input"}}}),
        );
        let (table, record, output) = (table(&f), row(&f, 1), field(&f, "summary"));
        let basis = f.basis().await;
        f.colleague("record.set", json!({"tableId":if related {2} else {1},"recordId":if related {target.id} else {3},"values":{"notes":"Theirs"}}));
        closed(
            &f,
            basis,
            "ai.apply",
            json!({"tableId":table,"fieldId":output,"recordId":record,"results":[{"recordId":record,"text":"Generated"}]}),
            "record.set {records: [{id, values}]}",
        )
        .await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn view_filter_sort_and_group_ids_hold_field_definitions() {
    for method in ["setFilterTree", "setSorts", "setGroups"] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let (table, view, source) = (table(&f), f.disk().inspect().unwrap()["tables"][0]["views"][0]["id"].bare().clone(), field(&f, "notes"));
            let basis = f.basis().await;
            f.colleague("field.set", json!({"tableId":1,"fieldId":if related {3} else {2},"kind":"text"}));
            let mut params = json!({"tableId":table,"viewId":view});
            if method == "setFilterTree" {
                params["tree"] = json!({"conjunction":"and","children":[{"group":{"conjunction":"or","children":[{"condition":{"fieldId":source,"operator":"is","value":"N"}}]}}]});
            } else {
                params["items"] = json!([{"fieldId":source,"direction":"ascending"}]);
            }
            let answer = f.write(basis, &format!("tableView.{method}"), params).await;
            // A filter, sort or group writes its field's name beside its id, not its type; the
            // source's type change is unrelated.
            answer.unwrap();
            f.kits.shutdown().await;
        }
    }
}

/// A condition's operator is one its field's kind takes, and the kind says how it compares (`01`
/// is `1` in a number field and not in a text field): a filter an agent writes rests on that, and
/// on no more of the kind (the test above: longText to text).
#[tokio::test]
async fn an_agents_filter_rests_on_what_its_fields_kinds_compare() {
    for add in [true, false] {
        for (field_id, kind, conflicts) in [(3, "number", true), (3, "singleSelect", true), (3, "url", false), (2, "text", false)] {
            let f = Fixture::new(Guard::Premise);
            let read = f.disk().inspect().unwrap()["tables"][0].clone();
            let notes = read["fields"][2]["id"].clone();
            let filter = json!({"kind":"group","conjunction":"and","children":[
                {"kind":"group","conjunction":"or","children":[{"kind":"condition","field":notes,"operator":"is","value":"1"}]}]});
            let (command, params) = if add {
                ("tableView.add", json!({"table":read["id"],"title":"Ones","filter":filter}))
            } else {
                ("tableView.set", json!({"id":read["views"][0]["id"],"filter":filter}))
            };
            let basis = f.basis().await;
            f.colleague("field.set", json!({"tableId":1,"fieldId":field_id,"kind":kind}));
            let before = f.bytes();
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}],"check":false})).await;
            if conflicts {
                let error = conflict(answer, "changed");
                assert!(error["conflicts"].to_string().contains(notes.as_str().unwrap()), "{error}");
                assert_eq!(before, f.bytes(), "{command} after the field became {kind}");
            } else {
                answer.unwrap_or_else(|error| panic!("{command} after field {field_id} became {kind}: {error}"));
            }
            f.kits.shutdown().await;
        }
    }
}
