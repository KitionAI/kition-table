//! The public file path must keep all 100,000 records across a save and reopen.
//! Exercise bulk writes and inspect every row so a missing batch cannot hide behind a count.
use kition_table_file::{CreateOptions, FieldSpec, TableFile, TableOp, TableSpec};
use serde_json::{Map, Value};

#[test]
fn a_hundred_thousand_rows_survive_a_save_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    const COUNT: i64 = 100_000;
    const BATCH: i64 = 5_000;
    let bytes = {
        let mut file = TableFile::create_in_memory(&CreateOptions { title: "Scale".into(), ..Default::default() })?;
        let field = FieldSpec { name: "title".into(), title: "Title".into(), field_type: "text".into(), primary: true, ..Default::default() };
        let table = file.create_table(&TableSpec { title: "Rows".into(), fields: vec![field], ..Default::default() })?;
        for batch in 0..COUNT / BATCH {
            let records =
                (batch * BATCH..(batch + 1) * BATCH).map(|row| Map::from_iter([("title".into(), Value::String(format!("Record {row}")))])).collect();
            file.transact(&[TableOp::RecordsCreate { table_id: table.id, at: None, records }])?;
        }
        assert_eq!(file.count_records(table.id)?, COUNT);
        file.content_bytes()?
    };
    let reopened = TableFile::open_bytes(&bytes)?;
    let tables = reopened.list_tables()?;
    let rows = tables.iter().find(|table| table.title == "Rows").ok_or("missing table after reopening")?;
    assert_eq!(reopened.count_records(rows.id)?, COUNT);
    let records = reopened.list_record_values(rows.id, &["title".into()])?;
    assert_eq!(i64::try_from(records.len())?, COUNT);
    for (index, record) in records.iter().enumerate() {
        assert_eq!(record.values.get("title"), Some(&Value::String(format!("Record {index}"))));
    }
    assert_eq!(reopened.content_bytes()?, bytes);
    Ok(())
}
