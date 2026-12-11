use super::*;
use base64::Engine as _;

fn ids(f: &Fixture) -> (Value, Value, Value) {
    let doc = f.disk();
    (
        doc.inspect().unwrap()["tables"][0]["id"].bare().clone(),
        json!(doc.file().get_record(1, 1).unwrap().row_key),
        doc.inspect().unwrap()["tables"][0]["fields"][2]["id"].bare().clone(),
    )
}

#[tokio::test]
async fn type_changes_and_field_deletion_hold_the_column_values() {
    for delete in [true, false] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let (table, _, field) = ids(&f);
            let basis = f.basis().await;
            f.colleague("record.set", json!({"tableId":1,"recordId":2,"values":{if related {"notes"} else {"title"}:"Theirs"}}));
            let mut params = json!({"tableId":table,"fieldId":field});
            if !delete {
                params["kind"] = json!("text");
            }
            let answer = f.write(basis, if delete { "field.delete" } else { "field.set" }, params).await;
            // A type change converts no cell, so a cell written meanwhile stays under the new
            // type.
            if related && delete {
                conflict(answer, "changed");
            } else {
                answer.unwrap();
            }
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn bulk_operations_hold_selected_sources_only() {
    for method in ["bulkCopy", "bulkDelete"] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let (table, record, _) = ids(&f);
            let basis = f.basis().await;
            f.colleague("record.set", json!({"tableId":1,"recordId":if related {1} else {2},"values":{"notes":"Theirs"}}));
            let answer = f.write(basis, &format!("record.{method}"), json!({"tableId":table,"rowKeys":[record]})).await;
            if related {
                conflict(answer, "changed");
            } else {
                answer.unwrap();
            }
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn imports_hold_schema_and_written_rows_and_an_upsert_is_refused() {
    // Append and replace are an agent's file.import {path, table, writeMode} (the fixture writes
    // the bytes to a file). An upsert by key columns (`uniqueBy`) is the editor's: refused naming
    // file.import; what it rests on is the editor's own path: bindings/wasm/tests/
    // declarations_independent.rs (the file.runImport upsert row); what it writes:
    // crates/formats/import/src/tests.rs, run_upserts_by_key_and_adds_missing_fields.
    for mode in ["append", "replace", "upsert"] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let (table, _, _) = ids(&f);
            let basis = f.basis().await;
            if mode == "append" && related {
                f.colleague("field.set", json!({"tableId":1,"fieldId":3,"title":"Changed mapping"}));
            } else if mode == "replace" && !related {
                f.colleague("table.set", json!({"tableId":1,"title":"Theirs"}));
            } else {
                f.colleague("record.set", json!({"tableId":1,"recordId":if related {1} else {2},"values":{"notes":"Theirs"}}));
            }
            let params = json!({"fileName":"in.csv","content":base64::engine::general_purpose::STANDARD.encode("Title,Notes\nOne,Mine\n"),"target":{"kind":"existingTable","tableId":table},"writeMode":mode,"schemaMode":"preserve","uniqueBy":if mode == "upsert" {json!(["Title"])} else {json!([])}});
            if mode == "upsert" {
                closed(&f, basis, "file.runImport", params, "file.import {path, table?, writeMode?}").await;
                f.kits.shutdown().await;
                continue;
            }
            let answer = f.write(basis, "file.runImport", params).await;
            if related {
                conflict(answer, "changed");
            } else {
                answer.unwrap();
            }
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn outside_rereads_do_not_undo_or_redo_the_colleague() {
    for redo in [true, false] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            let (table, record, _) = ids(&f);
            let basis = f.basis().await;
            f.write(basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"notes":"Mine"}})).await.unwrap();
            if redo {
                let basis = f.basis().await;
                f.write(basis, "history.undo", json!({})).await.unwrap();
            }
            let basis = f.basis().await;
            f.colleague("record.set", json!({"tableId":1,"recordId":if related {1} else {2},"values":{"notes":"Theirs"}}));
            let answer = f.write(basis, if redo { "history.redo" } else { "history.undo" }, json!({})).await.unwrap();
            // A long text merges per character: the colleague's typing stays, and the step takes
            // back or puts again only the agent's own characters.
            let notes = f.disk().file().get_record(1, if related { 1 } else { 2 }).unwrap().values["notes"].as_str().unwrap_or_default().to_owned();
            assert!(notes.contains("Theirs"), "{notes}");
            if related {
                assert_eq!(notes.contains("Mine"), redo, "{notes}");
            } else {
                assert_eq!(notes, "Theirs");
            }
            // The session reconciles the outside reread and keeps its own undo history. The
            // step takes back
            // or puts again only the agent's own edit; the colleague's value stays.
            assert_eq!(answer["completed"][0]["result"]["done"], true, "the reread keeps the session's undo history");
            if !related {
                assert_eq!(f.disk().file().get_record(1, 1).unwrap().values["notes"], if redo { "Mine" } else { "N" });
            }
            f.kits.shutdown().await;
        }
    }
}

#[tokio::test]
async fn destructive_commands_hold_removed_links_and_child_values() {
    let mut mismatches = Vec::new();
    for method in ["edit.transact", "file.runImport", "table.delete", "record.bulkCopy"] {
        for related in [true, false] {
            let f = Fixture::new(Guard::Premise);
            f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
            f.colleague("table.add", json!({"title":"Other"}));
            let (table, record, _) = ids(&f);
            let target = f.disk().file().get_record(1, 2).unwrap().row_key;
            let basis = f.basis().await;
            if related {
                f.colleague("recordLink.replace", json!({"tableId":1,"recordId":1,"fieldId":4,"targetRowKeys":[target]}));
            } else {
                f.colleague("table.set", json!({"tableId":2,"title":"Theirs"}));
            }
            let params = match method {
                "edit.transact" => json!({"ops":[{"op":"records.delete","tableId":table,"rowKeys":[record]}]}),
                "file.runImport" => {
                    json!({"fileName":"in.csv","content":base64::engine::general_purpose::STANDARD.encode("Title,Notes\nOne,Mine\n"),"target":{"kind":"existingTable","tableId":table},"writeMode":"replace","schemaMode":"preserve"})
                }
                "table.delete" => json!({"tableId":table}),
                _ => json!({"tableId":table,"rowKeys":[record]}),
            };
            let before = f.bytes();
            let answer = f.write(basis, method, params).await;
            // Bulk copy copies stored cells; link display values and Link objects are omitted.
            let must_refuse = related && method != "record.bulkCopy";
            if answer.is_err() != must_refuse {
                mismatches.push(format!("{method}, related={related}: {answer:?}"));
            } else if must_refuse {
                assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
                assert_eq!(before, f.bytes());
            } else if method == "record.bulkCopy" {
                assert_eq!(f.disk().file().list_records(1).unwrap().last().unwrap().values["friends"], json!([]));
            }
            f.kits.shutdown().await;
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[tokio::test]
async fn table_deletion_holds_child_cell_values() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Other"}));
        let (table, _, _) = ids(&f);
        let basis = f.basis().await;
        if related {
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"notes":"Theirs"}}));
        } else {
            f.colleague("table.set", json!({"tableId":2,"title":"Theirs"}));
        }
        let before = f.bytes();
        let answer = f.write(basis, "table.delete", json!({"tableId":table})).await;
        assert_eq!(answer.is_err(), related, "{answer:?}");
        if related {
            assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
            assert_eq!(before, f.bytes());
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn an_import_with_field_overrides_is_refused_naming_file_import() {
    // An agent imports with file.import {path, table?, writeMode?}; a column imported as a link
    // (`fieldOverrides`) is the editor's. That the override rests on its target table (deleted:
    // refused `deleted`) is the editor's own path: bindings/wasm/tests/declarations_independent.rs,
    // every_write_rests_on_what_its_handler_reads (the file.runImport row with `fieldOverrides`);
    // what it writes: crates/formats/import/src/tests.rs,
    // field_overrides_retitle_and_retype_but_never_into_computed_types.
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Other"}));
        let table = f.disk().inspect().unwrap()["tables"][0]["id"].bare().clone();
        let basis = f.basis().await;
        if related {
            f.colleague("table.delete", json!({"tableId":2}));
        } else {
            f.colleague("record.set", json!({"tableId":1,"recordId":1,"values":{"notes":"Theirs"}}));
        }
        let params = json!({"fileName":"in.csv","content":base64::engine::general_purpose::STANDARD.encode("Title,Linked\nOne,\n"),"target":{"kind":"existingTable","tableId":table},"writeMode":"append","schemaMode":"preserve","fieldOverrides":[{"index":1,"kind":"linkToRecord","options":{"targetTable":2}}]});
        closed(&f, basis, "file.runImport", params, "file.import {path, table?, writeMode?}").await;
        f.kits.shutdown().await;
    }
}
