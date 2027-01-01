use kition_kdm::{Origin, OriginKind};
use kition_table_api::tables::{BLANK_TABLE_RECORDS, add_table, blank_table_seed, default_table_seed, seed_to_spec};
use kition_table_file::{CreateOptions, FieldSpec, TableSpec};
use serde_json::json;

use super::*;

fn b64(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
}

fn new_file() -> TableFile {
    let mut file = TableFile::create_in_memory(&CreateOptions::default()).unwrap();
    file.set_origin(Origin::person("test"));
    file
}

const PEOPLE: &str = "Name,Score,Joined\nAda,10,2024-01-02\nGrace,7.5,2024-02-03\n";

#[test]
fn preview_answers_the_contracts_preview_response() {
    let answer = preview(&json!({ "fileName": "people.csv", "content": b64(PEOPLE) })).unwrap();
    assert_eq!(answer["importToken"], import_token(PEOPLE.as_bytes()));
    assert!(answer["importToken"].as_str().unwrap().starts_with("sha256:"));
    assert!(answer.get("expiresAt").is_none(), "the kit's previews do not expire");
    assert_eq!(answer["source"], json!({ "kind": "upload", "uploadName": "people.csv" }));
    assert_eq!(answer["filename"], "people.csv");
    assert_eq!(answer["format"], "csv");
    assert_eq!(answer["encoding"], "utf-8");
    assert_eq!(answer["delimiter"], ",");
    assert_eq!((answer["rowCount"].as_i64(), answer["fieldCount"].as_i64()), (Some(2), Some(3)));
    let types: Vec<&str> = answer["fields"].as_array().unwrap().iter().map(|field| field["kind"].as_str().unwrap()).collect();
    assert_eq!(types, ["text", "number", "date"]);
    assert_eq!(answer["sampleRows"][1], json!(["Grace", 7.5, "2024-02-03"]));
    assert_eq!(answer["warnings"], json!([]));
    assert_eq!(answer["sheets"], json!([]));
}

#[test]
fn preview_reads_a_workspace_source_and_refuses_bad_ones() {
    let answer = preview(&json!({
        "source": { "kind": "workspace", "workspacePath": "./data\\people.tsv" },
        "content": b64("a\tb\n1\t2\n"),
    }))
    .unwrap();
    assert_eq!(answer["source"], json!({ "kind": "workspace", "workspacePath": "data/people.tsv" }));
    assert_eq!(answer["filename"], "people.tsv");
    assert_eq!(answer["format"], "tsv");
    let refuse = |params: Value| preview(&params).unwrap_err().to_string();
    assert_eq!(refuse(json!({ "source": { "kind": "workspace", "workspacePath": "../x.csv" }, "content": "" })), "Import source path is invalid");
    assert_eq!(refuse(json!({ "content": b64(PEOPLE) })), "Import file is required");
    assert_eq!(refuse(json!({ "fileName": "a.csv", "content": "not base64!" })), "Import file content must be base64");
    assert_eq!(refuse(json!({ "fileName": "a.txt", "content": b64(PEOPLE) })), "Only CSV, TSV, XLSX, XLSM, XLS, and ODS files can be imported");
    assert_eq!(refuse(json!({ "fileName": "a.xlsx", "content": b64("not a zip") })), "invalid XLSX workbook");
    assert_eq!(refuse(json!({ "fileName": "a.csv", "content": b64("\n\n") })), "invalid delimited file");
}

/// A file of one column has no delimiter to find: a heading and at least one row are a table of one
/// column, a delimiter inside quotes or in a few of its rows a part of the text. A file without
/// rows is refused (case regressions/issue-import-one-column).
#[test]
fn a_file_of_one_column_is_a_table_of_one_column() {
    let address = "Address\nBerlin\n12 Main St, Springfield\nOslo\n";
    for (name, content, title, rows) in [
        ("people.csv", "Email\nada@example.com\n", "Email", vec!["ada@example.com"]),
        ("people.tsv", "Email\r\n\r\nada@example.com\r\ngrace@example.com", "Email", vec!["ada@example.com", "grace@example.com"]),
        ("people.csv", "Name\n\"Doe, Jane\"\n,,\nAda\n", "Name", vec!["Doe, Jane", "Ada"]),
        ("people.csv", address, "Address", vec!["Berlin", "12 Main St, Springfield", "Oslo"]),
    ] {
        let answer = preview(&json!({ "fileName": name, "content": b64(content) })).unwrap();
        assert_eq!((answer["fieldCount"].as_u64(), answer["rowCount"].as_u64()), (Some(1), Some(rows.len() as u64)), "{content:?}: {answer}");
        let mut file = new_file();
        let mut params = run_params(json!({ "kind": "newTable", "documentId": 1, "tableTitle": "One" }), "append", "auto", content);
        params["fileName"] = json!(name);
        let result = run_as_import(&mut file, 1, "One.ktable", &params).unwrap();
        let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
        assert_eq!(table.fields.iter().map(|field| field.title.as_str()).collect::<Vec<_>>(), [title], "{content:?}");
        let records = file.list_records(table.id).unwrap();
        assert_eq!(records.iter().map(|record| record.values[&table.fields[0].name].clone()).collect::<Vec<_>>(), rows, "{content:?}");
    }
    // The columns a delimiter does find are read as they were.
    let wide = preview(&json!({ "fileName": "a.csv", "content": b64("Name;Score\nAda;1\n") })).unwrap();
    assert_eq!((&wide["delimiter"], &wide["fieldCount"]), (&json!(";"), &json!(2)));
    for empty in ["", "\n\n", " \n", "Email\n", ",,\n,,\n", "Email\n,,\n", ";;\n;;\n"] {
        let error = preview(&json!({ "fileName": "a.csv", "content": b64(empty) })).unwrap_err().to_string();
        assert_eq!(error, "invalid delimited file", "{empty:?}");
    }
}

/// The principal of [`import_origin`].
const IMPORT_PRINCIPAL: &str = "import";

/// Another origin than the file's own: an import writes as whatever the file's origin is.
fn import_origin() -> Origin {
    Origin::new(OriginKind::Import, IMPORT_PRINCIPAL)
}

/// [`run`] as [`import_origin`].
fn run_as_import(file: &mut TableFile, document_id: i64, path: &str, params: &Value) -> ApiResult<Value> {
    let previous = file.origin().clone();
    file.set_origin(import_origin());
    let answer = run(file, document_id, path, params);
    file.set_origin(previous);
    answer
}

fn run_params(target: Value, write_mode: &str, schema_mode: &str, content: &str) -> Value {
    json!({ "target": target, "writeMode": write_mode, "schemaMode": schema_mode, "fileName": "people.csv", "content": b64(content) })
}

#[test]
fn run_into_a_new_table_creates_its_fields_and_records_as_the_import_origin() {
    let mut file = new_file();
    let params = run_params(json!({ "kind": "newTable", "documentId": 1, "tableTitle": "People" }), "append", "auto", PEOPLE);
    let result = run_as_import(&mut file, 1, "People.ktable", &params).unwrap();
    assert_eq!(
        result,
        json!({
            "documentId": 1, "tableId": result["tableId"], "path": "People.ktable",
            "rowsTotal": 2, "rowsCreated": 2, "rowsUpdated": 0, "rowsSkipped": 0,
            "fieldsCreated": 3, "fieldsUpdated": 0, "warnings": [],
        })
    );
    let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
    assert_eq!(table.title, "People");
    let shape: Vec<(&str, &str, bool)> = table.fields.iter().map(|f| (f.title.as_str(), f.field_type.as_str(), f.is_primary)).collect();
    assert_eq!(shape, [("Name", "text", true), ("Score", "number", false), ("Joined", "date", false)]);
    assert_eq!(table.views.len(), 1);
    let records = file.list_records(table.id).unwrap();
    assert_eq!(records[1].values[&table.fields[1].name], json!(7.5));
    assert_eq!(records[0].values[&table.fields[1].name], json!(10));
    // Written as the file's origin was then: writes of an `import` origin are no undo step.
    assert!(!file.can_undo());
    let (history, _) = file.list_record_history(table.id, records[0].id, 0, 0).unwrap();
    assert!(history.iter().all(|entry| entry.actor == IMPORT_PRINCIPAL), "{history:?}");
    // A `newDocument` target is a new table in the open document.
    let params = run_params(json!({ "kind": "newDocument", "path": "Other.ktable", "tableTitle": "Copy" }), "append", "auto", PEOPLE);
    let copy = run_as_import(&mut file, 1, "People.ktable", &params).unwrap();
    assert_eq!(file.get_table(copy["tableId"].as_i64().unwrap()).unwrap().title, "Copy");
    assert_eq!(file.list_tables().unwrap().len(), 2);
}

#[test]
fn run_into_a_starter_table_replaces_its_default_schema() {
    let mut file = new_file();
    let table = file.create_table(&seed_to_spec(&default_table_seed("Table"))).unwrap();
    file.create_record(table.id, json!({ table.fields[0].name.clone(): "Old" }).as_object().unwrap()).unwrap();
    let params = run_params(json!({ "kind": "existingTable", "tableId": table.id }), "replace", "auto", "Title,Points\nA,1\nB,2\n");
    let result = run_as_import(&mut file, 1, "", &params).unwrap();
    assert_eq!((result["fieldsUpdated"].as_i64(), result["fieldsCreated"].as_i64()), (Some(2), Some(0)));
    assert!(result.get("path").is_none());
    let after = file.get_table(table.id).unwrap();
    let shape: Vec<(&str, &str)> = after.fields.iter().map(|f| (f.title.as_str(), f.field_type.as_str())).collect();
    assert_eq!(shape, [("Title", "text"), ("Points", "number")]);
    // The schema was replaced, so the records were too.
    assert_eq!(file.list_records(table.id).unwrap().len(), 2);
}

/// `auto` looks at the records as it writes: an append, or an upsert, into a table that still has
/// the default fields and a record that holds something keeps both (case
/// regressions/issue-import-auto-keeps-records). A record of blank cells holds nothing.
#[test]
fn run_with_auto_into_a_starter_table_that_holds_a_record_keeps_it() {
    for (mode, held, kept) in [("append", "Old", true), ("upsert", "Old", true), ("append", " ", false)] {
        let mut file = new_file();
        let table = add_table(&mut file, &blank_table_seed("Table")).unwrap();
        let title = table.fields[0].name.clone();
        file.create_record(table.id, json!({ title.clone(): held }).as_object().unwrap()).unwrap();
        let mut params = run_params(json!({ "kind": "existingTable", "tableId": table.id }), mode, "auto", "Title,Points\nOld,1\nB,2\n");
        if mode == "upsert" {
            params["uniqueBy"] = json!(["Title"]);
        }
        let result = run_as_import(&mut file, 1, "", &params).unwrap();
        let after = file.get_table(table.id).unwrap();
        let titles: Vec<&str> = after.fields.iter().map(|field| field.title.as_str()).collect();
        let rows = file.list_records(table.id).unwrap();
        let held: Vec<&str> = rows.iter().filter_map(|record| record.values.get(&title)?.as_str()).collect();
        let counts = ["fieldsUpdated", "fieldsCreated", "rowsUpdated", "rowsCreated"].map(|name| result[name].as_i64().unwrap());
        if kept {
            assert_eq!(titles, ["Title", "Status", "Notes", "Points"], "{mode}");
            let (added, expected) = if mode == "append" { (2, vec!["Old", "Old", "B"]) } else { (1, vec!["Old", "B"]) };
            assert_eq!(rows.len(), BLANK_TABLE_RECORDS + 1 + added, "{mode}");
            assert_eq!(held, expected, "{mode}");
            assert_eq!(counts, if mode == "append" { [0, 1, 0, 2] } else { [0, 1, 1, 1] }, "{mode}");
        } else {
            assert_eq!(titles, ["Title", "Points"], "{mode}");
            assert_eq!(held, ["Old", "B"], "{mode}");
            assert_eq!(counts, [2, 0, 0, 2], "{mode}");
        }
    }
}

#[test]
fn run_into_a_blank_starter_table_replaces_its_empty_records() {
    let mut file = new_file();
    // A blank table a person starts, with its empty records ready to type into.
    let table = add_table(&mut file, &blank_table_seed("Table")).unwrap();
    assert_eq!(file.list_records(table.id).unwrap().len(), BLANK_TABLE_RECORDS);
    let params = run_params(json!({ "kind": "existingTable", "tableId": table.id }), "append", "auto", "Title,Points\nA,1\nB,2\n");
    let result = run_as_import(&mut file, 1, "", &params).unwrap();
    assert_eq!(result["rowsCreated"].as_i64(), Some(2));
    // The table takes the file's columns as its fields: Notes, which the file has no column for, goes.
    let fields = file.get_table(table.id).unwrap().fields;
    let shape: Vec<(&str, &str)> = fields.iter().map(|field| (field.title.as_str(), field.field_type.as_str())).collect();
    assert_eq!(shape, [("Title", "text"), ("Points", "number")]);
    assert!(fields.iter().all(|field| field.title != "Notes"));
    // The imported rows, not the empty records followed by them.
    let rows = file.list_records(table.id).unwrap();
    let title = &file.get_table(table.id).unwrap().fields[0].name;
    let titles: Vec<&Value> = rows.iter().map(|record| &record.values[title]).collect();
    assert_eq!(titles, [&json!("A"), &json!("B")]);
}

fn scores_table(file: &mut TableFile) -> (i64, String, String) {
    let spec = TableSpec {
        title: "Scores".into(),
        fields: vec![
            FieldSpec { title: "Name".into(), field_type: "text".into(), primary: true, ..FieldSpec::default() },
            FieldSpec { title: "Score".into(), field_type: "number".into(), ..FieldSpec::default() },
        ],
        ..TableSpec::default()
    };
    let table = file.create_table(&spec).unwrap();
    let (name, score) = (table.fields[0].name.clone(), table.fields[1].name.clone());
    file.create_record(table.id, json!({ name.clone(): "Ada", score.clone(): 1 }).as_object().unwrap()).unwrap();
    (table.id, name, score)
}

#[test]
fn run_upserts_by_key_and_adds_missing_fields() {
    let mut file = new_file();
    let (table_id, name, score) = scores_table(&mut file);
    let mut params = run_params(
        json!({ "kind": "existingTable", "tableId": table_id }),
        "upsert",
        "preserve",
        "Name,Score,Team\nAda,9,Red\nLin,4,Blue\n,3,Gray\n",
    );
    params["uniqueBy"] = json!(["name"]);
    let result = run_as_import(&mut file, 1, "", &params).unwrap();
    assert_eq!(
        (result["rowsCreated"].as_i64(), result["rowsUpdated"].as_i64(), result["rowsSkipped"].as_i64(), result["fieldsCreated"].as_i64()),
        (Some(1), Some(1), Some(1), Some(1))
    );
    let records = file.list_records(table_id).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!((records[0].values[&name].clone(), records[0].values[&score].clone()), (json!("Ada"), json!(9)));
    let team = file.get_table(table_id).unwrap().fields.iter().find(|f| f.title == "Team").unwrap().name.clone();
    assert_eq!(records[1].values[&team], "Blue");
}

/// A table of `csv`, with its id and the names of its fields.
fn table_of(csv: &str) -> (TableFile, i64, Vec<String>) {
    let mut file = new_file();
    let target = json!({ "kind": "newTable", "tableTitle": "Stock" });
    let created = run_as_import(&mut file, 1, "", &run_params(target, "append", "auto", csv)).unwrap();
    let table_id = created["tableId"].as_i64().unwrap();
    let names = file.get_table(table_id).unwrap().fields.iter().map(|field| field.name.clone()).collect();
    (file, table_id, names)
}

/// An upsert of `csv` into the table by its first field, and its answer.
fn upsert(file: &mut TableFile, table_id: i64, key: &str, csv: &str) -> Value {
    let mut params = run_params(json!({ "kind": "existingTable", "tableId": table_id }), "upsert", "preserve", csv);
    params["uniqueBy"] = json!([key]);
    run_as_import(file, 1, "", &params).unwrap()
}

/// What the field `name` holds in each record.
fn column(file: &TableFile, table_id: i64, name: &str) -> Vec<Value> {
    file.list_records(table_id).unwrap().iter().map(|record| record.values.get(name).cloned().unwrap_or(Value::Null)).collect()
}

/// A checkbox's cell that says neither yes nor no leaves the record's box as it is.
#[test]
fn an_upsert_reads_checkboxes_and_keeps_what_a_cell_does_not_say() {
    let (mut file, table_id, names) = table_of("Name,Listed\nPen,yes\nInk,no\nPad,yes\nCap,no\n");
    assert_eq!(file.get_table(table_id).unwrap().fields[1].field_type, "checkbox");
    let result = upsert(&mut file, table_id, "name", "Name,Listed\nPen,1\nInk,是\nPad,unknown\nCap,x\nPin,?\nNib,\n");
    assert_eq!((&result["rowsUpdated"], &result["rowsCreated"]), (&json!(4), &json!(2)));
    assert_eq!(column(&file, table_id, &names[1]), [json!(true), json!(true), json!(true), json!(true), Value::Null, Value::Null]);
    // The answer counts the cells left out; an empty one is none of them.
    let message = "2 cells of the checkbox field \"Listed\" say neither yes nor no and were left out: the box of an updated record stays as it was, a new record's is unchecked.";
    assert_eq!(result["warnings"], json!([{ "code": "checkbox_unread", "message": message, "severity": "warning", "column": 2 }]));

    let result = upsert(&mut file, table_id, "name", "Name,Listed\nPen,off\n");
    assert_eq!(result["warnings"], json!([]));
    assert_eq!(column(&file, table_id, &names[1])[0], json!(false));
    // A row whose key is a checkbox that says nothing has no key.
    let result = upsert(&mut file, table_id, "listed", "Name,Listed\nInk,unknown\n");
    assert_eq!((&result["rowsSkipped"], &result["rowsUpdated"]), (&json!(1), &json!(0)));
    assert!(
        result["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("1 cell of the checkbox field \"Listed\" says neither yes nor no and was left out")
    );
}

/// Two rows of one record: the second writes the cells it has and leaves what the first wrote.
#[test]
fn a_later_row_of_an_upsert_keeps_what_an_earlier_one_wrote() {
    let (mut file, table_id, names) = table_of("Name,Listed,Score\nPen,yes,1\nInk,yes,1\n");
    upsert(&mut file, table_id, "name", "Name,Listed,Score\nPen,0,2\nPen,unknown,\nInk,,5\nInk,no,\n");
    assert_eq!(column(&file, table_id, &names[1]), [json!(false), json!(false)]);
    assert_eq!(column(&file, table_id, &names[2]), [json!(2), json!(5)]);
}

#[test]
fn an_upsert_matches_new_keys_in_the_same_batch() {
    let (mut file, table_id, names) = table_of("Item,Qty,Color\nPen,1,Black\n");
    let result = upsert(&mut file, table_id, "Item", "Item,Qty,Color\nInk,4,Blue\nInk,6,\n");
    assert_eq!(column(&file, table_id, &names[0]), [json!("Pen"), json!("Ink")], "{result}");
    assert_eq!(column(&file, table_id, &names[1]), [json!(1), json!(6)]);
    assert_eq!(column(&file, table_id, &names[2]), [json!("Black"), json!("Blue")]);
    assert_eq!((&result["rowsCreated"], &result["rowsUpdated"]), (&json!(1), &json!(1)));
}

/// Keys that come again while their records wait take the later cells, in the order of the file.
#[test]
fn an_upsert_matches_new_keys_that_come_again_and_again() {
    let (mut file, table_id, names) = table_of("Item,Qty,Color\nPen,1,Black\n");
    let orders = 2 * write::IMPORT_BATCH;
    let mut csv = String::from("Item,Qty,Color\n");
    for i in 0..orders {
        csv.push_str(&format!("Item {i},1,Blue\nItem {i},{i},\n"));
    }
    csv.push_str("Item 0,,Red\nPen,7,\n");
    let result = upsert(&mut file, table_id, "Item", &csv);
    assert_eq!((&result["rowsCreated"], &result["rowsUpdated"]), (&json!(orders), &json!(orders + 2)));
    let records = file.list_records(table_id).unwrap();
    assert_eq!(records.len(), orders + 1);
    assert_eq!(records[0].values[&names[1]], 7);
    assert_eq!((&records[1].values[&names[1]], &records[1].values[&names[2]]), (&json!(0), &json!("Red")));
    assert!(records[2..].iter().enumerate().all(|(at, record)| record.values[&names[1]] == at + 1 && record.values[&names[2]] == "Blue"));
}

#[test]
fn an_upsert_matches_new_keys_after_a_full_batch() {
    let (mut file, table_id, names) = table_of("Item,Qty,Color\nPen,1,Black\n");
    let mut csv = String::from("Item,Qty,Color\n");
    for i in 0..write::IMPORT_BATCH {
        csv.push_str(&format!("Item {i},4,Blue\n"));
    }
    csv.push_str("Item 0,6,\nPen,,Red\n,7,Gray\n");
    let result = upsert(&mut file, table_id, "Item", &csv);
    assert_eq!(result["rowsCreated"], write::IMPORT_BATCH);
    assert_eq!(result["rowsUpdated"], 2);
    assert_eq!(result["rowsSkipped"], 1);
    let records = file.list_records(table_id).unwrap();
    assert_eq!(records.len(), write::IMPORT_BATCH + 1);
    assert_eq!(records[0].values[&names[2]], "Red");
    assert_eq!(records[1].values[&names[0]], "Item 0");
    assert_eq!(records[1].values[&names[1]], 6);
    assert_eq!(records[1].values[&names[2]], "Blue");
    assert!(records[2..].iter().all(|record| record.values[&names[1]] == 4));
}

#[test]
fn an_upsert_matches_each_part_of_a_key_separately() {
    // Two different pairs read alike if joined with a unit separator.
    for (seed, csv) in [("a,b\u{1f}c,10\n", "a\u{1f}b,c,99\n"), ("", "a,b\u{1f}c,10\na\u{1f}b,c,99\n")] {
        let (mut file, id, names) = table_of(&format!("Item,Store,Qty\nPen,Center,2\n{seed}"));
        let mut params = run_params(json!({ "kind": "existingTable", "tableId": id }), "upsert", "preserve", &format!("Item,Store,Qty\n{csv}"));
        params["uniqueBy"] = json!(["Item", "Store"]);
        let result = run_as_import(&mut file, 1, "", &params).unwrap();
        assert_eq!(result["rowsUpdated"], 0, "{csv:?}");
        assert_eq!(column(&file, id, &names[0]), ["Pen", "a", "a\u{1f}b"]);
        assert_eq!(column(&file, id, &names[1]), ["Center", "b\u{1f}c", "c"]);
        assert_eq!(column(&file, id, &names[2]), [json!(2), json!(10), json!(99)]);
    }
}

#[test]
fn an_upsert_matches_each_choice_in_a_key_separately() {
    let mut file = new_file();
    let mut seed = run_params(json!({ "kind": "newTable", "tableTitle": "Stock" }), "append", "auto", "Colors,Qty\nDark Blue,10\n");
    seed["fieldOverrides"] = json!([{ "index": 0, "kind": "multiSelect" }]);
    let id = run_as_import(&mut file, 1, "", &seed).unwrap()["tableId"].as_i64().unwrap();
    let fields = file.get_table(id).unwrap().fields;
    let result = upsert(&mut file, id, "Colors", "Colors,Qty\n\"Dark,Blue\",99\n\"Dark,Blue\",100\n");
    assert_eq!(column(&file, id, &fields[0].name), [json!(["Dark Blue"]), json!(["Dark", "Blue"])]);
    assert_eq!(column(&file, id, &fields[1].name), [json!(10), json!(100)]);
    assert_eq!((&result["rowsCreated"], &result["rowsUpdated"]), (&json!(1), &json!(1)));

    // Commas alone select nothing. Commas around a real choice leave it as the key.
    let empty = upsert(&mut file, id, "Colors", "Colors,Qty\n\",\",10\n\",,\",99\n");
    assert_eq!(empty["rowsSkipped"], 2, "{empty}");
    assert_eq!((&empty["rowsCreated"], &empty["rowsUpdated"]), (&json!(0), &json!(0)));
    assert_eq!(column(&file, id, &fields[1].name), [json!(10), json!(100)]);
    let valid = upsert(&mut file, id, "Colors", "Colors,Qty\n\",Dark Blue,\",0\n");
    assert_eq!(valid["rowsUpdated"], 1);
    assert_eq!(column(&file, id, &fields[1].name), [json!(0), json!(100)]);
}

/// Only an empty cell, or a checkbox's that says nothing, is left out: a number written as `NaN`
/// is no number, and clears the one there was.
#[test]
fn an_upsert_clears_a_number_the_file_says_is_none() {
    let (mut file, table_id, names) = table_of("Name,Score\nAda,7\nBob,8\n");
    let result = upsert(&mut file, table_id, "name", "Name,Score\nAda,NaN\nBob,\n");
    assert_eq!(result["warnings"], json!([]));
    assert_eq!(column(&file, table_id, &names[1]), [Value::Null, json!(8)]);
}

#[test]
fn run_replace_writes_large_sources_in_batches() {
    let mut file = new_file();
    let (table_id, _, _) = scores_table(&mut file);
    let mut content = String::from("Name,Score\n");
    for index in 0..(write::IMPORT_BATCH * 2 + 7) {
        content.push_str(&format!("Item {index},{index}\n"));
    }
    let params = run_params(json!({ "kind": "existingTable", "tableId": table_id }), "replace", "preserve", &content);
    let result = run_as_import(&mut file, 1, "", &params).unwrap();
    assert_eq!(result["rowsCreated"].as_u64(), Some(write::IMPORT_BATCH as u64 * 2 + 7));
    assert_eq!(file.count_records(table_id).unwrap(), write::IMPORT_BATCH as i64 * 2 + 7);
}

#[test]
fn run_refuses_bad_requests() {
    let mut file = new_file();
    let (table_id, _, _) = scores_table(&mut file);
    let target = json!({ "kind": "existingTable", "tableId": table_id });
    let mut refuse = |params: Value| run_as_import(&mut file, 1, "", &params).unwrap_err().to_string();
    assert_eq!(refuse(run_params(target.clone(), "merge", "auto", PEOPLE)), "writeMode must be append, replace, or upsert");
    assert_eq!(refuse(run_params(target.clone(), "append", "keep", PEOPLE)), "schemaMode must be auto, preserve, or replace");
    assert_eq!(refuse(run_params(target.clone(), "upsert", "auto", PEOPLE)), "upsert requires uniqueBy fields");
    assert_eq!(refuse(run_params(json!({ "kind": "newTable" }), "append", "auto", PEOPLE)), "newTable target requires tableTitle");
    assert_eq!(refuse(run_params(json!({ "kind": "elsewhere" }), "append", "auto", PEOPLE)), "unsupported import target");
    assert_eq!(refuse(run_params(json!({ "kind": "existingTable", "tableId": 99 }), "append", "auto", PEOPLE)), "Table does not exist");
    let mut stale = run_params(target, "append", "auto", PEOPLE);
    stale["importToken"] = json!(import_token(b"another file"));
    assert_eq!(refuse(stale), "Import preview token is invalid or expired");
}

#[test]
fn field_overrides_retitle_and_retype_but_never_into_computed_types() {
    let fields = parse::parse("a.csv", ImportSource::default(), "", PEOPLE.as_bytes()).unwrap().fields;
    let overrides = vec![
        FieldOverride { index: 0, title: " Person ".into(), field_type: "longText".into(), options: None },
        FieldOverride { index: 1, title: String::new(), field_type: "formula".into(), options: None },
        FieldOverride { index: 7, title: "Nobody".into(), field_type: "text".into(), options: None },
    ];
    let out = write::apply_overrides(&fields, &overrides);
    assert_eq!((out[0].title.as_str(), out[0].field_type.as_str()), ("Person", "longText"));
    assert_eq!((out[1].title.as_str(), out[1].field_type.as_str()), ("Score", "number"));
}

#[test]
fn codes_come_back_from_an_export_as_the_file_had_them() {
    const CODES: &str = "Code,Phone,Card,Amount\n01000,+8613800138000,6222021234567890123,0.5\n00020,,6222021234567890131,-12\n";
    let mut file = new_file();
    let params = run_params(json!({ "kind": "newTable", "documentId": 1, "tableTitle": "Codes" }), "append", "auto", CODES);
    let result = run_as_import(&mut file, 1, "Codes.ktable", &params).unwrap();
    let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
    let kinds: Vec<&str> = table.fields.iter().map(|field| field.field_type.as_str()).collect();
    assert_eq!(kinds, ["text", "text", "text", "number"]);
    assert_eq!(kition_table_api::records::export_csv(&file, table.id).unwrap().1, CODES);
}

/// One sheet of a name, an amount and a due date, saved in each workbook format the import reads.
const WORKBOOKS: [(&str, &[u8]); 4] = [
    ("scores.xlsx", include_bytes!("../fixtures/scores.xlsx")),
    ("scores.xlsm", include_bytes!("../fixtures/scores.xlsm")),
    ("scores.xls", include_bytes!("../fixtures/scores.xls")),
    ("scores.ods", include_bytes!("../fixtures/scores.ods")),
];

#[test]
fn preview_reads_every_workbook_format() {
    for (name, bytes) in WORKBOOKS {
        let content = base64::engine::general_purpose::STANDARD.encode(bytes);
        let answer = preview(&json!({ "fileName": name, "content": content })).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(answer["format"], name.rsplit_once('.').unwrap().1, "{name}");
        assert_eq!((answer["rowCount"].as_i64(), answer["fieldCount"].as_i64()), (Some(2), Some(3)), "{name}");
        let types: Vec<&str> = answer["fields"].as_array().unwrap().iter().map(|field| field["kind"].as_str().unwrap()).collect();
        assert_eq!(types, ["text", "number", "date"], "{name}");
        assert_eq!(answer["sampleRows"][0], json!(["Alpha", 12.5, "2026-01-15"]), "{name}");
        assert_eq!(answer["sheets"].as_array().map(Vec::len), Some(1), "{name}");
    }
}

#[test]
fn run_imports_a_legacy_workbook_into_a_new_table() {
    let mut file = new_file();
    let content = base64::engine::general_purpose::STANDARD.encode(WORKBOOKS[2].1);
    let params = json!({
        "fileName": "scores.xls",
        "content": content,
        "target": { "kind": "newTable", "documentId": 1, "tableTitle": "Scores" },
        "writeMode": "append",
        "schemaMode": "auto",
    });
    let result = run_as_import(&mut file, 1, "Scores.ktable", &params).unwrap();
    assert_eq!((result["rowsCreated"].as_i64(), result["fieldsCreated"].as_i64()), (Some(2), Some(3)));
    let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
    let records = file.list_records(table.id).unwrap();
    let values: Vec<Value> = table.fields.iter().map(|field| records[0].values[&field.name].clone()).collect();
    assert_eq!(values, [json!("Alpha"), json!(12.5), json!("2026-01-15")]);
}

#[test]
fn a_damaged_workbook_is_named_by_its_format() {
    for name in ["a.xlsm", "a.xls", "a.ods"] {
        let error = preview(&json!({ "fileName": name, "content": b64("not a workbook") })).unwrap_err().to_string();
        assert_eq!(error, format!("invalid {} workbook", name.rsplit_once('.').unwrap().1.to_uppercase()));
    }
}

fn encoded(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A sheet of [`workbook`]: its name, its `state` and its cells (`A1`, a text).
type SheetOf<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

/// An Excel workbook with `sheets`, base64.
fn workbook(sheets: &[SheetOf<'_>]) -> String {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const TIES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let (mut names, mut ties, mut parts) = (String::new(), String::new(), Vec::new());
    for (index, (name, state, cells)) in sheets.iter().enumerate() {
        names.push_str(&format!(r#"<sheet name="{name}" sheetId="{0}" state="{state}" r:id="rId{0}"/>"#, index + 1));
        ties.push_str(&format!(r#"<Relationship Id="rId{0}" Type="{TIES}/worksheet" Target="worksheets/sheet{0}.xml"/>"#, index + 1));
        let cells: String = cells
            .iter()
            .map(|(at, text)| format!(r#"<row><c r="{at}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c></row>"#))
            .collect();
        let sheet = format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{cells}</sheetData></worksheet>"#);
        parts.push((format!("xl/worksheets/sheet{}.xml", index + 1), sheet));
    }
    let book = format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{TIES}"><sheets>{names}</sheets></workbook>"#);
    parts.push(("xl/workbook.xml".to_owned(), book));
    let ties = format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{ties}</Relationships>"#);
    parts.push(("xl/_rels/workbook.xml.rels".to_owned(), ties));
    let mut file = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, part) in parts {
        file.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut file, part.as_bytes()).unwrap();
    }
    encoded(&file.finish().unwrap().into_inner())
}

/// Two sheets with the same columns: `Q1` holds the record A, `Q2` the record B.
const QUARTERS: &[u8] = include_bytes!("../fixtures/two-sheets.xlsx");

/// The token of a preview is of the sheet it showed: a run of the same file that reads another
/// sheet (or names none, so reads the first) is refused, not written.
#[test]
fn a_run_reads_the_sheet_the_preview_showed() {
    let content = encoded(QUARTERS);
    let shown = preview(&json!({ "fileName": "quarters.xlsx", "content": content, "sheet": "Q2" })).unwrap();
    assert_eq!((shown["selectedSheet"].as_str(), shown["sampleRows"][0].clone()), (Some("Q2"), json!(["B", 2])));
    let mut file = new_file();
    let run_of = |sheet: Option<&str>| {
        let mut params = json!({
            "fileName": "quarters.xlsx",
            "content": content,
            "importToken": shown["importToken"],
            "target": { "kind": "newTable", "documentId": 1, "tableTitle": "Quarter" },
            "writeMode": "append",
            "schemaMode": "auto",
        });
        if let Some(sheet) = sheet {
            params["sheet"] = json!(sheet);
        }
        params
    };
    for other in [None, Some("Q1")] {
        let error = run_as_import(&mut file, 1, "", &run_of(other)).unwrap_err().to_string();
        assert_eq!(error, "Import preview token is invalid or expired", "{other:?}");
    }
    let result = run_as_import(&mut file, 1, "", &run_of(Some("Q2"))).unwrap();
    let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
    let records = file.list_records(table.id).unwrap();
    assert_eq!(records.iter().map(|record| record.values[&table.fields[0].name].clone()).collect::<Vec<_>>(), [json!("B")]);
}

/// Two sheets may differ by a space at the end of their names alone. The preview, its token and the run all
/// read the one that was named: Replace took the other one's rows (case regressions/issue-import-sheet-exact-name).
#[test]
fn a_sheet_is_read_by_its_exact_name() {
    let content = workbook(&[("Data", "visible", &[("A1", "Name"), ("A2", "Old")]), ("Data ", "visible", &[("A1", "Name"), ("A2", "New")])]);
    let shown = |sheet: &str| preview(&json!({ "fileName": "a.xlsx", "content": content, "sheet": sheet })).unwrap();
    for (sheet, name) in [("Data", "Old"), ("Data ", "New")] {
        let shown = shown(sheet);
        assert_eq!((shown["selectedSheet"].as_str(), shown["sampleRows"].clone()), (Some(sheet), json!([[name]])));
    }
    let mut file = new_file();
    let (table_id, field, _) = scores_table(&mut file);
    let replace = |sheet: &str, token: &Value| {
        json!({
            "fileName": "a.xlsx",
            "content": content,
            "sheet": sheet,
            "importToken": token,
            "target": { "kind": "existingTable", "tableId": table_id },
            "writeMode": "replace",
            "schemaMode": "preserve",
        })
    };
    let names = |file: &TableFile| file.list_records(table_id).unwrap().iter().map(|record| record.values[&field].clone()).collect::<Vec<_>>();
    let token = shown("Data ")["importToken"].clone();
    for (sheet, refused) in [("Data", "Import preview token is invalid or expired"), (" Data", "selected workbook sheet does not exist")] {
        assert_eq!(run_as_import(&mut file, 1, "", &replace(sheet, &token)).unwrap_err().to_string(), refused, "{sheet:?}");
        assert_eq!(names(&file), ["Ada"], "{sheet:?}");
    }
    run_as_import(&mut file, 1, "", &replace("Data ", &token)).unwrap();
    assert_eq!(names(&file), ["New"]);
}

/// A sheet with one stray cell far from its data describes millions of cells: it is refused before
/// they are laid out. The workbook's other sheets are read without it, and a preview of the sheet
/// itself still lists them, so another can be chosen.
#[test]
fn a_sheet_with_a_far_away_cell_is_refused_with_its_name() {
    let refused = "The sheet \"Stray\" is too large to import: its cells reach row 600001 and column 10, and at most 5000000 cells are read. \
                   Delete the cells far from the data and import the file again.";
    let xlsx = encoded(include_bytes!("../fixtures/far-cell.xlsx"));
    let stray = preview(&json!({ "fileName": "far.xlsx", "content": xlsx, "sheet": "Stray" })).unwrap();
    assert_eq!((stray["selectedSheet"].as_str(), stray["fieldCount"].as_i64()), (Some("Stray"), Some(0)));
    assert_eq!(stray["warnings"], json!([{ "code": "sheet_too_large", "message": refused, "severity": "error" }]));
    assert_eq!(stray["sheets"].as_array().unwrap().iter().map(|sheet| sheet["name"].clone()).collect::<Vec<_>>(), ["Data", "Stray"]);
    let mut file = new_file();
    let tables = file.list_tables().unwrap().len();
    let params = json!({
        "fileName": "far.xlsx",
        "content": xlsx,
        "sheet": "Stray",
        "importToken": stray["importToken"],
        "target": { "kind": "newTable", "documentId": 1, "tableTitle": "Stray" },
        "writeMode": "append",
        "schemaMode": "auto",
    });
    assert_eq!(run_as_import(&mut file, 1, "", &params).unwrap_err().to_string(), refused);
    assert_eq!(file.list_tables().unwrap().len(), tables);
    let answer = preview(&json!({ "fileName": "far.xlsx", "content": xlsx })).unwrap();
    assert_eq!((answer["selectedSheet"].as_str(), answer["rowCount"].as_i64()), (Some("Data"), Some(1)));
    assert_eq!(answer["sheets"][1], json!({ "name": "Stray", "index": 1, "hidden": false, "rowCount": 600_000, "fieldCount": 10 }));
    // The same of an OpenDocument workbook, whose reader lays every sheet out.
    let ods = encoded(include_bytes!("../fixtures/far-cell.ods"));
    let stray = preview(&json!({ "fileName": "far.ods", "content": ods, "sheet": "Stray" })).unwrap();
    assert_eq!(stray["warnings"], json!([{ "code": "sheet_too_large", "message": refused, "severity": "error" }]));
    assert_eq!(stray["fieldCount"].as_i64(), Some(0));
    let answer = preview(&json!({ "fileName": "far.ods", "content": ods })).unwrap();
    assert_eq!((answer["selectedSheet"].as_str(), answer["rowCount"].as_i64()), (Some("Data"), Some(1)));
    assert_eq!(answer["sampleRows"], json!([["A", 1]]));
    assert_eq!(answer["sheets"][1], json!({ "name": "Stray", "index": 1, "hidden": false, "rowCount": 600_000, "fieldCount": 10 }));
}

/// The preview says which sheets cannot be imported and why, whichever sheet it shows, so that nobody
/// chooses one to find out (case regressions/issue-import-far-cell).
#[test]
fn a_preview_names_the_sheets_that_cannot_be_imported() {
    for (name, bytes) in
        [("far.xlsx", &include_bytes!("../fixtures/far-cell.xlsx")[..]), ("far.ods", &include_bytes!("../fixtures/far-cell.ods")[..])]
    {
        for sheet in ["Data", "Stray"] {
            let answer = preview(&json!({ "fileName": name, "content": encoded(bytes), "sheet": sheet })).unwrap();
            let unread = answer["unreadSheets"].as_array().unwrap();
            assert_eq!(unread.len(), 1, "{name}, {sheet}: {unread:?}");
            assert_eq!(unread[0]["name"], "Stray");
            assert!(unread[0]["message"].as_str().unwrap().starts_with("The sheet \"Stray\" is too large to import"), "{unread:?}");
        }
    }
    let whole = preview(&json!({ "fileName": "a.xlsx", "content": workbook(&[("Data", "visible", &[("A1", "Name"), ("A2", "Ada")][..])]) })).unwrap();
    assert!(whole.get("unreadSheets").is_none(), "{whole}");
}

/// A workbook whose first sheet is empty (a cover page): the preview says so, names a sheet that holds
/// something and lists them all, so another can be chosen; a run of the empty one writes nothing (case
/// regressions/issue-import-empty-first-sheet).
#[test]
fn a_workbook_whose_first_sheet_is_empty_lists_its_other_sheets() {
    let content = encoded(include_bytes!("../fixtures/empty-first-sheet.xlsx"));
    let empty = "The sheet \"Cover\" is empty. Import another sheet of the workbook, such as \"Data\".";
    let cover = preview(&json!({ "fileName": "a.xlsx", "content": content })).unwrap();
    assert_eq!((cover["selectedSheet"].as_str(), cover["fieldCount"].as_i64()), (Some("Cover"), Some(0)));
    assert_eq!(cover["warnings"], json!([{ "code": "sheet_empty", "message": empty, "severity": "error" }]));
    assert_eq!(cover["sheets"].as_array().unwrap().iter().map(|sheet| sheet["name"].clone()).collect::<Vec<_>>(), ["Cover", "Data"]);
    let run_of = |sheet: &str| {
        json!({
            "fileName": "a.xlsx",
            "content": content,
            "sheet": sheet,
            "target": { "kind": "newTable", "documentId": 1, "tableTitle": "Data" },
            "writeMode": "append",
            "schemaMode": "auto",
        })
    };
    let mut file = new_file();
    let tables = file.list_tables().unwrap().len();
    assert_eq!(run_as_import(&mut file, 1, "", &run_of("")).unwrap_err().to_string(), empty);
    assert_eq!(file.list_tables().unwrap().len(), tables);
    let result = run_as_import(&mut file, 1, "", &run_of("Data")).unwrap();
    assert_eq!(file.list_records(result["tableId"].as_i64().unwrap()).unwrap().len(), 1);
}

/// The sheet an empty one names in its place can be imported: it is another one, it is shown, it holds more
/// than spaces and it is not too large. Without such a sheet none is named (case
/// regressions/issue-import-empty-first-sheet).
#[test]
fn an_empty_sheet_names_only_a_sheet_that_can_be_imported() {
    let cover = ("Cover", "visible", &[("B2", " ")][..]);
    let blank = ("Blank", "visible", &[("A1", " "), ("C3", " ")][..]);
    let hidden = ("Lists", "hidden", &[("A1", "Name"), ("A2", "Hidden")][..]);
    let stray = ("Stray", "visible", &[("A1", "Name"), ("A2", "Far"), ("J600001", "x")][..]);
    let data = ("Data", "visible", &[("A1", "Name"), ("A2", "Ada")][..]);
    let read = |content: &str| preview(&json!({ "fileName": "a.xlsx", "content": content }));
    let mut file = new_file();
    let (table_id, field, _) = scores_table(&mut file);
    for (others, message) in [
        (vec![blank, hidden, stray, data], "The sheet \"Cover\" is empty. Import another sheet of the workbook, such as \"Data\"."),
        (vec![blank, hidden, stray], "The sheet \"Cover\" is empty."),
        (vec![hidden], "The sheet \"Cover\" is empty."),
        (vec![stray], "The sheet \"Cover\" is empty."),
    ] {
        let sheets = [vec![cover], others].concat();
        let content = workbook(&sheets);
        let empty = read(&content).unwrap();
        assert_eq!(empty["warnings"], json!([{ "code": "sheet_empty", "message": message, "severity": "error" }]));
        assert_eq!(empty["sheets"].as_array().map(Vec::len), Some(sheets.len()));
        assert_eq!((empty["sheets"][0]["fieldCount"].as_u64(), empty["sheets"][0]["rowCount"].as_u64()), (Some(0), Some(0)));
        // Replacing with it deletes nothing.
        let params = json!({
            "fileName": "a.xlsx",
            "content": content,
            "sheet": "Cover",
            "importToken": empty["importToken"],
            "target": { "kind": "existingTable", "tableId": table_id },
            "writeMode": "replace",
            "schemaMode": "auto",
        });
        assert_eq!(run_as_import(&mut file, 1, "", &params).unwrap_err().to_string(), message);
        let records = file.list_records(table_id).unwrap();
        assert_eq!(records.iter().map(|record| record.values[&field].clone()).collect::<Vec<_>>(), ["Ada"]);
    }
    let error = read(&workbook(&[cover, blank])).unwrap_err().to_string();
    assert_eq!(error, "Import source does not contain a header row", "no sheet holds anything");
}

/// Excel saves "CSV (Comma delimited)" in the computer's own encoding: GBK on a Chinese Windows,
/// Windows-1252 on a western one. Both are read, and the preview says which was.
#[test]
fn a_csv_that_is_not_utf8_is_read_in_the_encoding_excel_saves() {
    let read = |bytes: &[u8]| preview(&json!({ "fileName": "a.csv", "content": encoded(bytes) })).unwrap();
    let titles = |answer: &Value| answer["fields"].as_array().unwrap().iter().map(|field| field["title"].clone()).collect::<Vec<_>>();
    let chinese = read(b"\xc3\xfb\xb3\xc6,\xca\xfd\xc1\xbf\n\xc6\xbb\xb9\xfb,3\n\xce\xf7\xba\xec\xca\xc1,12\n");
    assert_eq!(chinese["encoding"], "gb18030");
    assert_eq!(titles(&chinese), ["名称", "数量"]);
    assert_eq!(chinese["sampleRows"], json!([["苹果", 3], ["西红柿", 12]]));
    assert_eq!(chinese["warnings"][0]["code"], "decoded_text");
    let western = read(b"Nome,Descri\xe7\xe3o\nJo\xe3o,A\xe7\xe3o \x805\nZo\xeb,\x93d\xe9j\xe0 vu\x94\n");
    assert_eq!(western["encoding"], "windows-1252");
    assert_eq!(titles(&western), ["Nome", "Descrição"]);
    assert_eq!(western["sampleRows"], json!([["João", "Ação €5"], ["Zoë", "“déjà vu”"]]));
    // Words whose accented letters would each make a Chinese character with the letter after it.
    let words = read(b"Name,Kind\nM\xfcller,a\nDESCRI\xc7\xc3O,b\nna\xefve,c\n");
    assert_eq!(words["sampleRows"], json!([["Müller", "a"], ["DESCRIÇÃO", "b"], ["naïve", "c"]]));
    // A character between two ASCII letters that no word could have there.
    let between = read(b"Title,Notes\nAda,A\xc4\xe3B\n");
    assert_eq!((between["encoding"].as_str(), between["sampleRows"].clone()), (Some("gb18030"), json!([["Ada", "A你B"]])));
    // The rows a run writes are the ones the preview showed.
    let mut file = new_file();
    let mut params = run_params(json!({ "kind": "newTable", "documentId": 1, "tableTitle": "Fruit" }), "append", "auto", "");
    params["content"] = json!(encoded(b"\xc3\xfb\xb3\xc6,\xca\xfd\xc1\xbf\n\xc6\xbb\xb9\xfb,3\n"));
    let result = run_as_import(&mut file, 1, "", &params).unwrap();
    let table = file.get_table(result["tableId"].as_i64().unwrap()).unwrap();
    assert_eq!(table.fields[0].title, "名称");
    assert_eq!(result["warnings"][0]["code"], "decoded_text");
    // Bytes no encoding here holds are still refused.
    // So is a damaged file whose mark says it is UTF-8.
    for bytes in [&b"\x83A\x81,\x90\n"[..], b"\xef\xbb\xbfName,Notes\nAda,\xc3\xfb\xb3\xc6\n"] {
        let error = preview(&json!({ "fileName": "a.csv", "content": encoded(bytes) })).unwrap_err().to_string();
        assert_eq!(error, "CSV and TSV imports must use UTF-8 encoding");
    }
}

/// Every row of a delimited file is filled up to the widest one: one row that reaches far makes a
/// small file millions of cells, and is refused before they are laid out.
#[test]
fn a_csv_with_one_far_reaching_row_is_refused() {
    let read = |rows: usize| {
        let text = format!("Name,City\n{}{}x\n", "a,b\n".repeat(rows), ",".repeat(1_999));
        preview(&json!({ "fileName": "a.csv", "content": b64(&text) }))
    };
    let error = read(2_600).unwrap_err().to_string();
    assert_eq!(
        error,
        "The file is too large to import: one of its 2602 rows reaches column 2000, and at most 5000000 empty cells are filled in. \
         Delete the cells far from the data and import the file again."
    );
    let answer = read(20).unwrap();
    assert_eq!((answer["rowCount"].as_i64(), answer["fieldCount"].as_i64()), (Some(21), Some(2_000)));
}
