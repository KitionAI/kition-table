//! What an agent reads a page at a time (`file.read`, `record.history`) fits in what it is given of
//! one step, so that `to` and `next` speak of the records it got: following `next` reads every
//! record once (regressions/issue-read-page-skips-records). Kition's tools cut a longer answer.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::paging::STEP_RESULT_LIMIT;
use kition_table_kit::{KitDocument, Origin, TableDocument};
use serde_json::{Value, json};

fn as_agent(doc: &mut TableDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute_as(command, params, &Origin::agent("ada").with_label("ai/run"))
}

/// A table of `count` records with a long title each, its id and its title field's.
fn long_table(count: usize) -> (TableDocument, String, String) {
    let mut doc = TableDocument::create("Notes.ktable", 0, 0).unwrap();
    let table = doc.inspect().unwrap()["tables"][0].clone();
    let title = table["fields"].as_array().unwrap().iter().find(|field| field["name"] == "title").unwrap()["id"].as_str().unwrap().to_owned();
    let table = table["id"].as_str().unwrap().to_owned();
    let records: Vec<Value> = (0..count).map(|i| json!({ "values": { title.as_str(): format!("{i}: {}", "long text ".repeat(150)) } })).collect();
    as_agent(&mut doc, "record.add", json!({ "table": table, "records": records })).unwrap();
    (doc, table, title)
}

/// Every item of `list`, following `next` from `command`'s first page; each page fits.
fn follow(doc: &mut TableDocument, command: &str, mut params: Value, list: &str) -> Vec<Value> {
    let mut found = Vec::new();
    loop {
        let page = as_agent(doc, command, params).unwrap();
        let items = page[list].as_array().unwrap();
        assert!(page.to_string().len() <= STEP_RESULT_LIMIT, "{command} answers {} bytes for {} items", page.to_string().len(), items.len());
        assert!(!items.is_empty(), "a page has at least one item: {page}");
        if command == "file.read" {
            assert_eq!((page["from"].as_u64(), page["to"].as_u64()), (Some(found.len() as u64 + 1), Some((found.len() + items.len()) as u64)));
        }
        found.extend(items.iter().cloned());
        if page.get("next").is_none() {
            assert_eq!(page["total"].as_u64(), Some(found.len() as u64), "the last page ends the list");
            return found;
        }
        assert_eq!(page["next"]["command"], command);
        params = page["next"]["params"].clone();
    }
}

#[test]
fn following_next_reads_every_record_once() {
    let (mut doc, table, title) = long_table(70);
    let view = doc.inspect().unwrap()["tables"][0]["views"][0]["id"].clone();
    for part in [json!({ "table": table }), json!({ "view": view, "limit": 200 })] {
        let records = follow(&mut doc, "file.read", part, "records");
        let order: Vec<String> =
            records.iter().map(|record| record["values"][title.as_str()].as_str().unwrap().split(':').next().unwrap().to_owned()).collect();
        assert_eq!(order, (0..70).map(|i| i.to_string()).collect::<Vec<_>>());
    }
}

#[test]
fn a_page_of_short_records_is_as_long_as_its_limit() {
    let (mut doc, table, _) = long_table(3);
    let page = as_agent(&mut doc, "file.read", json!({ "table": table, "limit": 2 })).unwrap();
    assert_eq!((page["records"].as_array().unwrap().len(), page["next"]["params"]["cursor"].as_str()), (2, Some("2")), "{page}");
}

#[test]
fn following_next_reads_a_record_s_history_once() {
    let (mut doc, table, title) = long_table(1);
    let record = as_agent(&mut doc, "file.read", json!({ "table": table })).unwrap()["records"][0]["id"].clone();
    for i in 0..20 {
        let values = json!({ title.as_str(): format!("{i}: {}", "other text ".repeat(100)) });
        as_agent(&mut doc, "record.set", json!({ "records": [{ "id": record, "values": values }] })).unwrap();
    }
    let entries = follow(&mut doc, "record.history", json!({ "id": record }), "entries");
    let after: Vec<&str> = entries
        .iter()
        .filter(|entry| entry["field"] == title.as_str())
        .map(|entry| entry["after"].as_str().unwrap().split(':').next().unwrap())
        .collect();
    assert_eq!(after, (0..20).rev().map(|i| i.to_string()).collect::<Vec<_>>(), "newest first, each once");
}

/// regressions/issue-read-page-skips-records: `next` is a step, and its cursor is in its `params`.
#[test]
fn a_refused_cursor_names_where_the_cursor_is() {
    let (mut doc, table, _) = long_table(1);
    let record = as_agent(&mut doc, "file.read", json!({ "table": table })).unwrap()["records"][0]["id"].clone();
    for (command, params) in
        [("file.read", json!({ "table": table, "cursor": "next" })), ("record.history", json!({ "id": record, "cursor": "next" }))]
    {
        let refused = as_agent(&mut doc, command, params).unwrap_err();
        assert!(refused.contains("`next.params.cursor`"), "{command}: {refused}");
    }
}
