use super::*;

#[tokio::test]
async fn ai_source_names_are_scoped_to_the_target_table() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        f.colleague("table.add", json!({"title":"Other","fields":[{"name":"title","title":"Title","kind":"text"}]}));
        let table = f.disk().inspect().unwrap()["tables"][0]["id"].bare().clone();
        let basis = f.basis().await;
        let target = f.disk().inspect().unwrap()["tables"][if related { 0 } else { 1 }]["fields"][0]["id"].bare().clone();
        f.colleague_model(json!([{"op":"set","target":target,"field":"name","value":"renamed"}]));
        let answer = f
            .write(
                basis,
                "field.add",
                json!({"tableId":table,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"title"}}}),
            )
            .await;
        if related {
            conflict(answer, "relocated");
        } else {
            answer.unwrap();
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn layout_paths_are_independent_when_null_becomes_an_object() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let (table, view, field) = {
            let doc = f.disk();
            let table = &doc.inspect().unwrap()["tables"][0];
            (table["id"].bare().clone(), table["views"][0]["id"].bare().clone(), table["fields"][2]["id"].bare().clone())
        };
        let basis = f.basis().await;
        f.colleague("tableView.setField", json!({"tableId":1,"viewId":1,"fieldId":if related {3} else {2},"position":7}));
        let answer = f.write(basis, "tableView.setField", json!({"tableId":table,"viewId":view,"fieldId":field,"position":2})).await;
        if related {
            assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
        } else {
            answer.unwrap();
        }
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
