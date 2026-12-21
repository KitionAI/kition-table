//! The ids the table mints for its objects are UUIDs v7 in the KDM's compact form (22 base-62
//! digits), as `ObjectId::new` makes them, and sort in the order they were made.

use kition_kdm::ObjectId;
use kition_table_file::ids;

#[test]
fn object_and_record_ids_are_in_the_compact_form_and_sort_in_order() {
    let first = ids::object();
    let second = ids::record();
    for id in [&first, &second] {
        assert_eq!(id.as_str().len(), 22, "{id:?}");
        assert!(!id.as_str().contains('-'), "{id:?}");
        assert!(ObjectId::is_minted_form(id.as_str()), "{id:?}");
        assert_eq!(ObjectId::from_u128(id.to_u128().unwrap_or_default()), *id);
    }
    assert!(first < second, "{first:?} then {second:?}");
}

/// When a document opens, its records are numbered in the order of their ids: the ids it mints
/// (UUIDs v7, read in the compact form) first, then any other id (one a host chose), whatever
/// their text. "0" sorts before every compact id as text, so a key on the text alone, or one that
/// took only the hyphenated form for a UUID, would number it first.
#[test]
fn an_open_numbers_compact_ids_before_other_ids() {
    use kition_table_file::kdm::model::RECORD;
    use kition_table_file::{CreateOptions, FieldSpec, ObjectKind, TableFile, TableSpec};
    use serde_json::{Map, json};
    let ok = |error: kition_table_file::TableFileError| -> ! { panic!("{error}") };
    let mut file = TableFile::create_in_memory(&CreateOptions::default()).unwrap_or_else(|e| ok(e));
    let table = file
        .create_table(&TableSpec {
            fields: vec![FieldSpec { name: "name".into(), title: "Name".into(), field_type: "text".into(), primary: true, ..FieldSpec::default() }],
            ..TableSpec::default()
        })
        .unwrap_or_else(|e| ok(e));
    let minted = file.create_record(table.id, &Map::new()).unwrap_or_else(|e| ok(e)).row_key;
    assert_eq!(minted.len(), 22, "{minted}");
    let table_object = ObjectId::from_string(file.tool_id(ObjectKind::Table, table.id).unwrap_or_default());
    let chosen = ObjectId::from_string("0");
    file.transact_as(&kition_kdm::Origin::system("test"), |tx| {
        let registers = json!({ "createdAt": "2026-12-21T00:00:00.000Z", "createdBy": "user:test" });
        tx.create_with_id(RECORD, &chosen, registers.as_object().cloned().unwrap_or_default())?;
        tx.list_insert(&table_object, "records", 0, &chosen)?;
        Ok(())
    })
    .unwrap_or_else(|e| ok(e));
    let changes = file.export_kdm_state_changes(&kition_kdm::Version::empty()).unwrap_or_else(|e| ok(e));
    let opened = TableFile::create_from_kdm_state_in_memory(&changes).unwrap_or_else(|e| ok(e));
    let numbered: Vec<(i64, String)> =
        opened.list_records(table.id).unwrap_or_else(|e| ok(e)).into_iter().map(|record| (record.id, record.row_key)).collect();
    let id_of = |key: &str| numbered.iter().find(|(_, row_key)| row_key == key).map(|(id, _)| *id);
    assert_eq!((id_of(&minted), id_of("0")), (Some(1), Some(2)), "{numbered:?}");
}
