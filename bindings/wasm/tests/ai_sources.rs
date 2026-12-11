//! What the editor's `ai.apply` (an AI field's answer written for a record) rests on when the AI
//! field's source is a computed field: the source's own inputs, the linked records it reads and
//! the record's links. An agent does not run `ai.apply` (it writes a field's value with
//! `record.set`), so the outside tests that checked these premises through a host
//! (`apps/kition-table/tests/outside`: `derived_values::derived_value_matrix`,
//! `handler_dependencies::computed_ai_sources_hold_their_inputs` and
//! `whole_record_rollup_ai_sources_hold_linked_values`) now check the agent's refusal, and the
//! premises are checked here, on what the guard reads of the call (`editor_under`, `covered_facts`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

fn id(doc: &TableDocument, table: i64, name: &str) -> String {
    let field = doc.file().list_fields(table).unwrap().into_iter().find(|field| field.name == name).unwrap();
    doc.file().tool_id(kition_table_file::ObjectKind::Field, field.id).unwrap()
}

fn local(doc: &TableDocument, table: i64, name: &str) -> i64 {
    doc.file().list_fields(table).unwrap().into_iter().find(|field| field.name == name).unwrap().id
}

/// The outside tests' document: a Sources table (title, notes) with two records, the starter
/// table's first record linked to the first of them, the computed field `input` of `kind` (with
/// `options`), and an AI field `summary` that summarizes `input`.
fn doc(kind: &str, options: Value) -> (TableDocument, Value) {
    let mut doc = TableDocument::create("Work.ktable", 0, 0).unwrap();
    for title in ["One", "Two", "Three"] {
        doc.execute("record.add", json!({"tableId":1,"values":{"title":title,"notes":"N"}})).unwrap();
    }
    doc.execute("table.add", json!({"title":"Sources","fields":[{"name":"title","kind":"text","primary":true},{"name":"notes","kind":"text"}]}))
        .unwrap();
    for title in ["Linked one", "Linked two"] {
        doc.execute("record.add", json!({"tableId":2,"values":{"title":title,"notes":"N"}})).unwrap();
    }
    doc.execute("field.add", json!({"tableId":1,"name":"friends","kind":"linkToRecord","options":{"targetTable":2}})).unwrap();
    let friends = local(&doc, 1, "friends");
    let target = doc.file().list_records(2).unwrap()[0].row_key.clone();
    doc.execute("recordLink.replace", json!({"tableId":1,"recordId":1,"fieldId":friends,"targetRowKeys":[target]})).unwrap();
    let mut options = options;
    if options.get("linkField").is_some() {
        options["linkField"] = json!(friends);
        if options.get("targetField").is_some() {
            options["targetField"] = json!(local(&doc, 2, "notes"));
        }
    }
    doc.execute("field.add", json!({"tableId":1,"name":"input","kind":kind,"formula":"{notes}","options":options})).unwrap();
    doc.execute("field.add", json!({"tableId":1,"name":"summary","kind":"ai","options":{"aiConfig":{"kind":"summarize","sourceFieldName":"input"}}}))
        .unwrap();
    let record = doc.file().get_record(1, 1).unwrap().row_key;
    let params = json!({"tableId":1,"fieldId":local(&doc, 1, "summary"),"recordId":1,"results":[{"recordId":record,"text":"Prepared answer"}]});
    (doc, params)
}

/// The fields `editor_under` holds of object `id`.
fn held(doc: &TableDocument, params: &Value, id: &str) -> Vec<String> {
    let under = doc.editor_under("ai.apply", params).unwrap().unwrap();
    under.premises.iter().filter(|premise| premise.id == json!(id)).flat_map(|premise| premise.fields.clone().unwrap_or_default()).collect()
}

#[test]
fn a_formula_source_holds_its_input_cell() {
    // was derived_value_matrix's "formula" row: the local source (`notes`) changed refuses.
    let (doc, params) = doc("formula", json!({}));
    let record = doc.file().get_record(1, 1).unwrap().row_key;
    let fields = held(&doc, &params, &record);
    assert!(fields.contains(&format!("values.{}", id(&doc, 1, "notes"))), "{fields:?}");
    assert!(fields.contains(&format!("values.{}", id(&doc, 1, "summary"))), "{fields:?}");
}

#[test]
fn lookup_and_rollup_sources_hold_the_linked_value_and_the_records_links() {
    // was derived_value_matrix's "lookup" and "rollup" rows and computed_ai_sources_hold_their_inputs:
    // the linked source changed refuses (`changed`), and so does the record's link membership.
    for (kind, options) in
        [("lookup", json!({"linkField":0,"targetField":0})), ("rollup", json!({"linkField":0,"targetField":0,"aggregation":"concatenate"}))]
    {
        let (doc, params) = doc(kind, options);
        let target = doc.file().list_records(2).unwrap()[0].row_key.clone();
        let fields = held(&doc, &params, &target);
        assert!(fields.contains(&format!("values.{}", id(&doc, 2, "notes"))), "{kind}: {fields:?}");
        let facts = doc.covered_facts("ai.apply", &params).unwrap();
        assert!(facts.iter().any(|(_, fact)| fact.starts_with("~linkCells")), "{kind}: the record's links: {facts:?}");
    }
}

#[test]
fn a_whole_record_rollup_source_holds_the_linked_records_values() {
    // was whole_record_rollup_ai_sources_hold_linked_values: a rollup without a target field
    // concatenates the linked records whole, so it rests on their values.
    let (doc, params) = doc("rollup", json!({"linkField":0,"aggregation":"concatenate"}));
    let target = doc.file().list_records(2).unwrap()[0].row_key.clone();
    let fields = held(&doc, &params, &target);
    for name in ["title", "notes"] {
        assert!(fields.contains(&format!("values.{}", id(&doc, 2, name))), "{name}: {fields:?}");
    }
}

#[test]
fn a_count_source_holds_the_records_links_only() {
    // was derived_value_matrix's "count" row: the membership changes refuse, the linked values do not.
    let (doc, params) = doc("rollup", json!({"linkField":0,"aggregation":"count"}));
    let facts = doc.covered_facts("ai.apply", &params).unwrap();
    assert!(facts.iter().any(|(_, fact)| fact.starts_with("~linkCells")), "{facts:?}");
    let target = doc.file().list_records(2).unwrap()[0].row_key.clone();
    let fields = held(&doc, &params, &target);
    assert!(!fields.contains(&format!("values.{}", id(&doc, 2, "notes"))), "{fields:?}");
}
