//! Comment threads on records and fields (feature `table.review.comments`): the shared comment
//! commands with the table's anchor (`src/comments.rs`). A thread is on a cell, cells of one field,
//! a range of cells, whole records or whole fields of one table; it carries the words selected in a
//! cell as its quote; it is saved in the file and read back as written; a thread whose records or
//! field are deleted stays, marked `orphaned`, and undo brings its place back.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kdm::comments_part::{CommentsRole, KitionComments};
use kition_kit::comments::CommentMembers;
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

fn run(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|err| panic!("{command} {params}: {err}"))
}

/// A table of three records; answers the document, the records' and fields' object ids
/// (`record:…`, `field:…` by title) and the table's (`table:…`).
fn table() -> (TableDocument, Vec<i64>, Vec<String>, std::collections::HashMap<String, String>, String) {
    let mut doc = TableDocument::create("Plan.ktable", 0, 0).unwrap();
    let mut records = Vec::new();
    for title in ["Brief", "Venue", "Date"] {
        records.push(run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }))["result"]["id"].as_i64().unwrap());
    }
    let ids = doc.collaboration_ids(&json!({ "tableId": 1, "recordIds": records })).unwrap();
    let record_ids = ids["records"].as_array().unwrap().iter().map(|pair| format!("record:{}", pair[1].as_str().unwrap())).collect();
    let fields = ids["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| (field[2].as_str().unwrap().to_owned(), format!("field:{}", field[1].as_str().unwrap())))
        .collect();
    let table = format!("table:{}", ids["table"].as_str().unwrap());
    (doc, records, record_ids, fields, table)
}

fn threads(doc: &mut TableDocument) -> Vec<Value> {
    run(doc, "comment.list", json!({}))["threads"].as_array().cloned().unwrap()
}

#[test]
fn a_thread_on_a_cell_carries_its_quote_and_is_saved_in_the_file() {
    let (mut doc, _, records, fields, table) = table();
    let anchor = json!({ "ids": [records[1]], "field": fields["title"], "quote": "Ven", "label": "Title · Venue" });
    let made = run(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Which venue?", "author": "user:ada", "name": "Ada" }));
    let id = made["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("thread:"), "{made}");
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 1);
    // The anchor reads back as written, with its table filled in.
    assert_eq!(
        listed[0]["anchor"],
        json!({ "ids": [records[1]], "field": fields["title"], "page": table, "quote": "Ven", "label": "Title · Venue" })
    );
    assert_eq!(listed[0]["comments"][0]["author"], "user:ada");
    assert!(listed[0].get("orphaned").is_none());
    assert!(doc.dirty(), "a comment is an edit of the file");
    let reply = run(&mut doc, "comment.reply", json!({ "id": id, "body": "The hall", "author": "user:bo" }));
    assert!(reply["id"].as_str().unwrap().starts_with("comment:"));
    run(&mut doc, "comment.resolve", json!({ "id": id }));
    // Saved and opened again: the same thread in the same place.
    let bytes = doc.saved_bytes().unwrap();
    let mut again = TableDocument::open("Plan.ktable", &bytes).unwrap();
    let read = threads(&mut again);
    assert_eq!(read.len(), 1);
    assert_eq!(read[0]["anchor"], listed[0]["anchor"]);
    assert_eq!(read[0]["resolved"], true);
    assert_eq!(read[0]["comments"].as_array().unwrap().len(), 2);
}

// regressions/issue-failed-run-undo
#[test]
fn comments_the_host_stored_are_no_edit() {
    let (mut doc, rows, records, fields, _) = table();
    let anchor = json!({ "ids": [records[1]], "field": fields["title"] });
    run(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Which venue?", "author": "Ada", "name": "Ada" }));
    let bytes = doc.saved_bytes().unwrap();
    // The host kept who Ada is.
    let mut list = run(&mut doc, "comment.list", json!({}));
    list["threads"][0]["comments"][0]["author"] = json!("user:ada");
    let part = KitionComments::from_list(CommentsRole::Mirror, &"0".repeat(64), &list).unwrap();

    let mut opened = TableDocument::open("Plan.ktable", &bytes).unwrap();
    opened.reconcile_comments(&part).unwrap();
    assert_eq!(threads(&mut opened)[0]["comments"][0]["author"], "user:ada");
    assert!(!opened.dirty(), "nobody edited the table");
    run(&mut opened, "record.set", json!({ "tableId": 1, "recordId": rows[0], "values": { "title": "Edited" } }));
    assert!(opened.dirty());
    run(&mut opened, "edit.undo", json!({}));
    assert!(!opened.dirty(), "the table is what was opened");
    assert_eq!(threads(&mut opened)[0]["comments"][0]["author"], "user:ada");
}

#[test]
fn ranges_whole_records_and_whole_fields_are_anchors() {
    let (mut doc, _, records, fields, table) = table();
    for anchor in [
        json!({ "ids": [records[0], records[1]], "field": fields["notes"] }),
        json!({ "ids": [records[0], records[1], fields["status"], fields["notes"]] }),
        json!({ "ids": [records[2]] }),
        json!({ "ids": [fields["status"]] }),
    ] {
        run(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Look" }));
    }
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 4);
    assert!(listed.iter().all(|thread| thread["anchor"]["page"] == table.as_str()));
}

#[test]
fn an_anchor_that_names_no_place_of_one_table_is_refused_with_the_one_form() {
    let (mut doc, _, records, fields, _) = table();
    let other = run(&mut doc, "table.add", json!({ "title": "People" }))["result"]["id"].as_i64().unwrap();
    let theirs = doc.collaboration_ids(&json!({ "tableId": other })).unwrap()["fields"][0][1].as_str().unwrap().to_owned();
    for (anchor, said) in [
        (json!({}), "`anchor` is"),
        (json!({ "ids": [] }), "`anchor` is"),
        (json!({ "ids": ["Venue"] }), "record (`record:…`)"),
        (json!({ "ids": ["record:nothing"] }), "not-found"),
        (json!({ "ids": [records[0], format!("field:{theirs}")] }), "one table"),
        (json!({ "ids": [fields["title"], records[0]] }), "records first"),
        (json!({ "ids": [records[0]], "quote": "Br" }), "one cell"),
        (json!({ "ids": [records[0]], "field": fields["title"], "range": { "start": 0, "end": 2 } }), "not a member"),
        (json!({ "ids": [records[0]], "page": "table:other" }), "not the table"),
    ] {
        let error = doc.execute("comment.add", json!({ "anchor": anchor, "body": "x" })).unwrap_err();
        assert!(error.contains(said), "{anchor}: {error}");
    }
    assert!(threads(&mut doc).is_empty(), "a refused comment leaves nothing");
}

#[test]
fn a_thread_whose_record_or_field_is_deleted_stays_orphaned_and_undo_brings_its_place_back() {
    let (mut doc, locals, records, fields, _) = table();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [records[1]], "field": fields["notes"] }, "body": "On the venue" }));
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [records[0], records[1]], "field": fields["title"] }, "body": "On two" }));
    run(&mut doc, "record.delete", json!({ "tableId": 1, "recordId": locals[1] }));
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 2, "a deleted record leaves its threads");
    let on = |listed: &[Value], body: &str| listed.iter().find(|thread| thread["comments"][0]["body"] == body).cloned().unwrap();
    assert_eq!(on(&listed, "On the venue")["orphaned"], true, "the cell's record is gone");
    assert!(on(&listed, "On two").get("orphaned").is_none(), "one of the range's records is left");
    run(&mut doc, "edit.undo", json!({}));
    assert!(threads(&mut doc).iter().all(|thread| thread.get("orphaned").is_none()), "undo brings the record back");
    // The field deleted: both threads on it lose their place.
    let notes =
        doc.collaboration_ids(&json!({ "tableId": 1 })).unwrap()["fields"].as_array().unwrap().iter().find(|field| field[2] == "notes").unwrap()[0]
            .as_i64()
            .unwrap();
    run(&mut doc, "field.delete", json!({ "tableId": 1, "fieldId": notes }));
    assert_eq!(on(&threads(&mut doc), "On the venue")["orphaned"], true);
}

#[test]
fn a_comment_is_one_undo_step_of_its_writer() {
    let (mut doc, _, records, fields, _) = table();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [records[0]], "field": fields["title"] }, "body": "First" }));
    assert_eq!(threads(&mut doc).len(), 1);
    run(&mut doc, "edit.undo", json!({}));
    assert!(threads(&mut doc).is_empty());
    run(&mut doc, "edit.redo", json!({}));
    assert_eq!(threads(&mut doc).len(), 1);
}

/// A commenter's thread lives in the stored KDM state alone (a read-only document's file is never
/// written, Kit UI protocol UI-R7): opened again with the file unchanged since (`fileUnchanged`),
/// the KDM state's threads stay; with a file changed since, the file wins, its comments with it.
#[test]
fn a_commenters_thread_in_the_stored_kdm_state_stays_while_the_file_is_unchanged() {
    let (mut doc, _, records, fields, _) = table();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [records[0]], "field": fields["title"] }, "body": "In the file" }));
    let bytes = doc.saved_bytes().unwrap();
    let mut commenter = TableDocument::open("Plan.ktable", &bytes).unwrap();
    let theirs = run(
        &mut commenter,
        "comment.add",
        json!({ "anchor": { "ids": [records[1], records[2]], "field": fields["status"] }, "body": "Can it wait?" }),
    );
    let (snapshot, blobs) = (commenter.snapshot().unwrap(), commenter.blobs().unwrap());

    let mut kept = TableDocument::open_with_kdm_state_keeping("Plan.ktable", &bytes, &snapshot, &blobs, true).unwrap();
    let listed = threads(&mut kept);
    assert_eq!(listed.iter().map(|thread| thread["comments"][0]["body"].as_str().unwrap()).collect::<Vec<_>>(), ["In the file", "Can it wait?"]);
    assert!(listed.iter().any(|thread| thread["id"] == theirs["id"]));

    let mut file_wins = TableDocument::open_with_kdm_state_keeping("Plan.ktable", &bytes, &snapshot, &blobs, false).unwrap();
    assert_eq!(threads(&mut file_wins).iter().map(|thread| thread["comments"][0]["body"].as_str().unwrap()).collect::<Vec<_>>(), ["In the file"]);
}
