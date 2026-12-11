use super::*;

#[tokio::test]
async fn an_ai_source_by_name_is_refused_naming_the_field_add_form() {
    // An agent names an AI field's source by id (`options.aiConfig.sourceField`). The name's
    // membership in the target table only is the editor's own path: bindings/wasm/tests/
    // declarations_independent.rs, every_write_rests_on_what_its_handler_reads (field.add row
    // with `sourceFieldName`).
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Other","fields":[{"name":"title","title":"Title","kind":"text"}]}));
        let table = f.disk().inspect().unwrap()["tables"][0]["id"].bare().clone();
        let basis = f.basis().await;
        let target = f.disk().inspect().unwrap()["tables"][if related { 0 } else { 1 }]["fields"][0]["id"].bare().clone();
        f.colleague_model(json!([{"op":"set","target":target,"field":"name","value":"renamed"}]));
        closed(
            &f,
            basis,
            "field.add",
            json!({"tableId":table,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"title"}}}),
            "field.add {table",
        )
        .await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn a_column_position_is_refused_naming_the_view_columns_form() {
    // An agent sets a view's columns with tableView.set {id, columns}; a column's place in one
    // view (`tableView.setField {position}`) is the editor's. That the place holds only its own
    // layout entry is the editor's own path: bindings/wasm/tests/stable_addresses.rs,
    // changed_layout_preimages_refuse_the_replaced_entry.
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let (table, view, field) = {
            let doc = f.disk();
            let table = &doc.inspect().unwrap()["tables"][0];
            (table["id"].bare().clone(), table["views"][0]["id"].bare().clone(), table["fields"][2]["id"].bare().clone())
        };
        let basis = f.basis().await;
        f.colleague("tableView.setField", json!({"tableId":1,"viewId":1,"fieldId":if related {3} else {2},"position":7}));
        closed(&f, basis, "tableView.setField", json!({"tableId":table,"viewId":view,"fieldId":field,"position":2}), "tableView.set {id, columns")
            .await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn link_target_content_is_an_existence_premise_only() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":1}}));
        let doc = f.disk();
        let table = doc.inspect().unwrap()["tables"][0]["id"].bare().clone();
        let record = doc.file().get_record(1, 1).unwrap().row_key;
        let target = doc.file().get_record(1, 2).unwrap().row_key;
        let field = doc.inspect().unwrap()["tables"][0]["fields"][3]["id"].bare().clone();
        let basis = f.basis().await;
        if related {
            f.colleague("record.delete", json!({"tableId":1,"recordId":2}));
        } else {
            f.colleague("record.set", json!({"tableId":1,"recordId":2,"values":{"notes":"Theirs"}}));
        }
        let answer = f.write(basis, "recordLink.replace", json!({"tableId":table,"recordId":record,"fieldId":field,"targetRowKeys":[target]})).await;
        if related {
            conflict(answer, "deleted");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}
