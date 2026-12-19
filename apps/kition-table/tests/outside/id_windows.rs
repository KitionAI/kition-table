use super::*;

#[tokio::test]
async fn receipt_ids_are_usable_and_guard_the_same_cell() {
    for related in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let doc = f.disk();
        let table = doc.file().kdm_state().objects_of_type("Table")[0].to_string();
        let record = doc.file().get_record(1, 1).unwrap().row_key;
        let basis = f.basis().await;
        f.colleague("record.set", json!({"tableId":1,"recordId":if related {1} else {2},"values":{"title":"Theirs"}}));
        let answer = f.write(basis, "record.set", json!({"tableId":table,"recordId":record,"values":{"title":"Mine"}})).await;
        if related {
            conflict(answer, "changed");
        } else {
            answer.unwrap();
            assert_eq!(f.disk().file().get_record(1, 1).unwrap().values["title"], "Mine");
        }
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn a_record_by_its_integer_is_refused_naming_its_id() {
    // The integer's window (an insertion above refuses `relocated`) is the editor's own path:
    // bindings/wasm/tests/editor_windows.rs, a_record_integer_holds_its_place_and_a_row_key_holds_none.
    for before in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let anchor = f.disk().file().get_record(1, if before { 1 } else { 3 }).unwrap().row_key;
        let basis = f.basis().await;
        f.colleague("edit.transact", json!({"ops":[{"op":"records.create","tableId":1,"at":{"before":anchor},"records":[{"title":"Theirs"}]}]}));
        closed(&f, basis, "record.set", json!({"tableId":1,"recordId":2,"values":{"title":"Mine"}}), "record.set {records: [{id, values}]}").await;
        f.kits.shutdown().await;
    }
}

#[tokio::test]
async fn a_widget_config_naming_fields_is_refused_naming_the_dashboard_form() {
    // A widget names its field in `query.field` by id; the editor's `config.tableId`/`fieldId`
    // (integer or UUID) and `dashboardId` are refused. The integer's window is the editor's own
    // path: bindings/wasm/tests/editor_windows.rs, a_widget_field_by_integer_holds_its_place_and_by_id_holds_none.
    for numeric in [true, false] {
        let f = Fixture::new(Guard::Premise);
        let doc = f.disk();
        let table = &doc.inspect().unwrap()["tables"][0];
        let stable_table = table["id"].bare().clone();
        let field = if numeric { json!(3) } else { table["fields"][2]["id"].bare().clone() };
        f.colleague("dashboard.set", json!({"dashboardId":"review","title":"Review"}));
        let basis = f.basis().await;
        f.colleague("field.add", json!({"tableId":1,"name":"before","order":1}));
        closed(
            &f,
            basis,
            "dashboard.set",
            json!({"dashboardId":"review","title":"Review","sourceTable":stable_table,"widgets":[{"id":"w","kind":"metric","config":{"tableId":stable_table,"fieldId":field}}]}),
            "dashboard.set {id, …}",
        )
        .await;
        f.kits.shutdown().await;
    }
}
