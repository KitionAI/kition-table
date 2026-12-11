//! Generation uses the same words and value domains as the engine.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use serde_json::{Value, json};

#[test]
fn schema_words_match_the_tables_domain() {
    let schema: Value = serde_json::from_str(kition_table_kit::MODEL_SCHEMA).unwrap();
    let embedded: Value = serde_json::from_str(include_str!("../../../crates/engine/file/src/kdm/kit-table.schema.json")).unwrap();
    assert_eq!(schema, embedded);
    for ty in ["Base", "Table", "Field", "View"] {
        assert_eq!(schema["types"][ty]["label"], "title");
    }
    assert_eq!(schema["types"]["Dashboard"]["label"], "title");
    for ty in ["Table", "Field"] {
        assert_eq!(schema["types"][ty]["fields"]["name"]["sample"], false);
    }
    assert_eq!(schema["types"]["Field"]["fields"]["kind"]["values"], json!(kition_table_file::kdm::words::stored_field_types()));
    assert_eq!(schema["types"]["View"]["fields"]["kind"]["values"], json!(kition_table_file::VIEW_TYPES));
    assert_eq!(schema["types"]["Record"]["fields"]["createdAt"]["readOnly"], true);
    assert_eq!(schema["types"]["Record"]["fields"]["createdAt"], json!({"kind":"string","readOnly":true,"optional":true}));
    assert_eq!(schema["types"]["View"]["fields"]["config"]["members"]["frozenColumnCount"]["minimum"], 0);
    kition_kit::kdm::Schema::parse(kition_table_kit::MODEL_SCHEMA).unwrap();
}
