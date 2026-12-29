//! When a record was last changed (`updatedAt`) where several write it: a draft that changes another cell
//! of a record the document changed too still merges in, and the time only goes later, whatever clock a
//! writer has and whoever undoes. (Two writes in one millisecond are the SDK's own test: `kition-kdm`, rule D3.)
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::time::Duration;

use kition_kdm::live_port::LiveRequest;
use kition_table_file::container;
use kition_table_kit::{KitDocument, Origin, TableDocument};
use serde_json::{Value, json};

const FILE: &str = "Times.ktable";

/// A table with the records "One" and "Two", as saved, and their integer ids.
fn saved() -> (Vec<u8>, [i64; 2]) {
    let mut doc = TableDocument::create(FILE, 0, 0).unwrap();
    let rows = ["One", "Two"].map(|title| run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }))["id"].as_i64().unwrap());
    (doc.saved_bytes().unwrap(), rows)
}

fn run(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))["result"].clone()
}

fn set(doc: &mut TableDocument, row: i64, field: &str, text: &str) {
    run(doc, "record.set", json!({ "tableId": 1, "recordId": row, "values": { field: text } }));
}

fn record(doc: &mut TableDocument, row: i64) -> Value {
    let page = run(doc, "record.list", json!({ "tableId": 1 }));
    page["items"].as_array().unwrap().iter().find(|record| record["id"] == row).unwrap().clone()
}

fn updated(doc: &mut TableDocument, row: i64) -> i64 {
    record(doc, row)["updatedAt"].as_i64().unwrap()
}

/// Another copy of `doc` on its line of changes: a draft, or a co-editor.
fn copy(doc: &TableDocument) -> TableDocument {
    TableDocument::open_with_kdm_state(FILE, &doc.saved_bytes().unwrap(), &doc.snapshot().unwrap(), &[]).unwrap()
}

/// Lets the clock go on, so that the next write has a later time.
fn later() {
    std::thread::sleep(Duration::from_millis(5));
}

// regressions/issue-draft-merge-updated-at
#[test]
fn a_draft_merges_in_beside_an_edit_of_the_same_record() {
    let merged = |theirs: (usize, &str), own: (usize, &str)| {
        let (bytes, rows) = saved();
        let mut doc = TableDocument::open(FILE, &bytes).unwrap();
        let mut draft = copy(&doc);
        let base = draft.version();
        set(&mut draft, rows[theirs.0], theirs.1, "From the draft");
        later();
        set(&mut doc, rows[own.0], own.1, "Meanwhile");
        let own_time = updated(&mut doc, rows[own.0]);
        let answer = doc.merge_changes(&draft.export_changes(&base).unwrap(), &Origin::agent("helper"));
        (doc, rows, own_time, answer)
    };
    for (theirs, own) in [((0, "notes"), (1, "title")), ((0, "notes"), (0, "title"))] {
        let (mut doc, rows, own_time, answer) = merged(theirs, own);
        answer.unwrap_or_else(|error| panic!("{theirs:?} beside {own:?}: {error}"));
        assert_eq!(record(&mut doc, rows[theirs.0])["values"][theirs.1], "From the draft");
        assert_eq!(record(&mut doc, rows[own.0])["values"][own.1], "Meanwhile");
        assert!(updated(&mut doc, rows[own.0]) >= own_time, "the later of the two times stays");
    }
    // The same cell is still a collision, named by the cell and not by the time.
    let (mut doc, rows, _, answer) = merged((0, "notes"), (0, "notes"));
    let error = answer.unwrap_err();
    assert!(!error.contains("updatedAt"), "{error}");
    assert_eq!(record(&mut doc, rows[0])["values"]["notes"], "Meanwhile", "a refused draft changes nothing");
}

/// `bytes` with every `updatedAt` in 2099: what a writer with a clock far ahead left, so the clock
/// here is the slow one.
fn ahead(bytes: &[u8]) -> Vec<u8> {
    let mut parts = container::read(bytes).unwrap();
    let mut content = String::new();
    for (at, part) in String::from_utf8(parts.content).unwrap().split("\"updatedAt\":\"").enumerate() {
        if at == 0 {
            content.push_str(part);
        } else {
            content.push_str("\"updatedAt\":\"2099");
            content.push_str(part.get(4..).unwrap());
        }
    }
    parts.content = content.into_bytes();
    container::write(&parts).unwrap()
}

fn apply(doc: &mut TableDocument, request: LiveRequest) {
    request.through(|wire| doc.import_changes(wire), str::to_owned).unwrap();
}

/// `author`'s changes reach `peer` through the room, as its change number `seq`.
fn submit(author: &mut TableDocument, peer: &mut TableDocument, seq: u64) {
    let bytes = LiveRequest::Export.through(|wire| author.export_changes(wire), str::to_owned).unwrap();
    assert!(!bytes.is_empty());
    apply(peer, LiveRequest::Receive(seq, bytes.clone(), None));
    apply(author, LiveRequest::Accept(seq, bytes));
}

// regressions/issue-updated-at-goes-back
#[test]
fn a_record_s_time_only_goes_later() {
    // A writer whose clock is behind the last one's.
    let (bytes, [row, _]) = saved();
    let bytes = ahead(&bytes);
    let mut ann = TableDocument::open(FILE, &bytes).unwrap();
    let last = updated(&mut ann, row);
    assert!(last > 4_070_000_000_000, "in 2099: {last}");
    set(&mut ann, row, "notes", "By a slower clock");
    assert_eq!((record(&mut ann, row)["values"]["notes"].as_str(), updated(&mut ann, row)), (Some("By a slower clock"), last));

    // Two people in one table: the same, and an undo.
    let mut ann = TableDocument::open(FILE, &bytes).unwrap();
    let mut bob = copy(&ann);
    for doc in [&mut ann, &mut bob] {
        apply(doc, LiveRequest::Start(0));
    }
    set(&mut bob, row, "notes", "By a slower clock");
    submit(&mut bob, &mut ann, 1);
    assert_eq!((updated(&mut ann, row), updated(&mut bob, row)), (last, last));
    assert_eq!(ann.snapshot().unwrap(), bob.snapshot().unwrap());

    let (bytes, [row, _]) = saved();
    let mut ann = TableDocument::open(FILE, &bytes).unwrap();
    let mut bob = copy(&ann);
    for doc in [&mut ann, &mut bob] {
        apply(doc, LiveRequest::Start(0));
    }
    later();
    set(&mut bob, row, "notes", "Bob's");
    submit(&mut bob, &mut ann, 1);
    later();
    set(&mut ann, row, "title", "Ann's");
    submit(&mut ann, &mut bob, 2);
    let anns = updated(&mut ann, row);
    later();
    run(&mut bob, "edit.undo", json!({}));
    submit(&mut bob, &mut ann, 3);
    for doc in [&mut ann, &mut bob] {
        let now = record(doc, row);
        assert_eq!((&now["values"]["title"], &now["values"]["notes"]), (&json!("Ann's"), &json!("")), "Bob took back his own");
        assert!(now["updatedAt"].as_i64().unwrap() >= anns, "Ann's change still shows: {now}");
    }
    assert_eq!(ann.snapshot().unwrap(), bob.snapshot().unwrap());
}

// regressions/issue-updated-at-missed
#[test]
fn an_undo_in_a_shared_table_and_a_changed_link_are_changes_of_the_record() {
    let (bytes, [one, two]) = saved();
    let mut ann = TableDocument::open(FILE, &bytes).unwrap();
    let mut bob = copy(&ann);
    for doc in [&mut ann, &mut bob] {
        apply(doc, LiveRequest::Start(0));
    }
    set(&mut bob, one, "notes", "Bob's");
    submit(&mut bob, &mut ann, 1);
    let mut last = updated(&mut bob, one);
    for (seq, command) in [(2, "edit.undo"), (3, "edit.redo")] {
        later();
        run(&mut bob, command, json!({}));
        submit(&mut bob, &mut ann, seq);
        let now = updated(&mut bob, one);
        assert!(now > last, "{command} is a change of the record: {now} after {last}");
        assert_eq!(updated(&mut ann, one), now, "for Ann too");
        last = now;
    }
    assert_eq!(ann.snapshot().unwrap(), bob.snapshot().unwrap());

    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let options = json!({ "targetTable": 1, "allowMultiple": true });
    let field =
        run(&mut doc, "field.add", json!({ "tableId": 1, "name": "related", "title": "Related", "kind": "linkToRecord", "options": options }))["id"]
            .clone();
    let key = record(&mut doc, two)["rowKey"].clone();
    let of_two = updated(&mut doc, two);
    let mut last = updated(&mut doc, one);
    for targets in [json!([key]), json!([]), json!([key])] {
        later();
        run(&mut doc, "recordLink.replace", json!({ "tableId": 1, "recordId": one, "fieldId": field, "targetRowKeys": targets }));
        let now = updated(&mut doc, one);
        assert!(now > last, "links {targets}: {now} after {last}");
        last = now;
    }
    assert_eq!(updated(&mut doc, two), of_two, "nobody changed the record linked to");
    // The link goes with the record it was to: nobody changed the one it was from.
    later();
    run(&mut doc, "record.delete", json!({ "tableId": 1, "recordId": two }));
    assert_eq!(updated(&mut doc, one), last);
}

// regressions/issue-link-back-keeps-time
#[test]
fn a_link_that_comes_back_with_the_record_it_is_to_leaves_the_time_of_the_record_it_is_from() {
    let (bytes, [one, two]) = saved();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let link =
        |name: &str, title: &str, options: Value| json!({ "tableId": 1, "name": name, "title": title, "kind": "linkToRecord", "options": options });
    let field = run(&mut doc, "field.add", link("related", "Related", json!({ "targetTable": 1, "allowMultiple": true })))["id"].clone();
    let key = record(&mut doc, two)["rowKey"].clone();
    run(&mut doc, "recordLink.replace", json!({ "tableId": 1, "recordId": one, "fieldId": field, "targetRowKeys": [key] }));
    apply(&mut doc, LiveRequest::Start(0));
    let links = |doc: &mut TableDocument| record(doc, one)["values"]["related"].as_array().map_or(0, Vec::len);
    let last = updated(&mut doc, one);
    let deletes = [("record.delete", json!({ "tableId": 1, "recordId": two })), ("field.delete", json!({ "tableId": 1, "fieldId": field }))];
    for (command, params) in deletes {
        for (command, params, left) in [(command, params, 0), ("edit.undo", json!({}), 1), ("edit.redo", json!({}), 0), ("edit.undo", json!({}), 1)] {
            later();
            run(&mut doc, command, params);
            assert_eq!((links(&mut doc), updated(&mut doc, one)), (left, last), "{command}: nobody changed the record");
        }
    }

    // A record added with its link, which the linked record shows from the other side, changes both.
    run(&mut doc, "field.add", link("back", "Back", json!({ "targetTable": 1, "allowMultiple": true, "symmetricField": field })));
    let of_one = record(&mut doc, one)["rowKey"].clone();
    later();
    run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "New", "back": [of_one] } }));
    assert_eq!(links(&mut doc), 2);
    assert!(updated(&mut doc, one) > last, "the record got a link to the new one");
}
