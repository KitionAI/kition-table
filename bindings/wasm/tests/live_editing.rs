//! The same public KDM state port used by the generated web document.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use kition_kdm::live_port::LiveRequest;
use kition_kit::KitDocument;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

fn apply(doc: &mut TableDocument, request: LiveRequest) {
    request.through(|wire| doc.import_changes(wire), str::to_owned).unwrap();
}

fn submit(author: &mut TableDocument, peer: &mut TableDocument, seq: u64) {
    let bytes = LiveRequest::Export.through(|wire| author.export_changes(wire), str::to_owned).unwrap();
    assert!(!bytes.is_empty());
    apply(peer, LiveRequest::Receive(seq, bytes.clone(), None));
    apply(author, LiveRequest::Accept(seq, bytes));
}

fn notes(doc: &mut TableDocument) -> Value {
    doc.call("record.list", &json!({"tableId":1})).unwrap()["result"]["items"][0]["values"]["notes"].clone()
}

#[test]
fn live_editing_long_text_and_undo_preserve_concurrent_first_typing() {
    for original in ["", "base"] {
        let mut a = TableDocument::create("Text.ktable", 0, 0).unwrap();
        let row = a.call("record.add", &json!({"tableId":1, "values":{"title":"first", "notes":original}})).unwrap()["result"]["id"].clone();
        let mut b = TableDocument::open_with_kdm_state("Text.ktable", &a.saved_bytes().unwrap(), &a.snapshot().unwrap(), &[]).unwrap();
        for doc in [&mut a, &mut b] {
            apply(doc, LiveRequest::Start(0));
        }
        for (doc, suffix) in [(&mut a, "甲"), (&mut b, "🙂")] {
            doc.call("record.set", &json!({"tableId":1, "recordId":row, "values":{"notes":format!("{original}{suffix}")}})).unwrap();
        }
        submit(&mut a, &mut b, 1);
        submit(&mut b, &mut a, 2);
        assert_eq!(notes(&mut a), json!(format!("{original}甲🙂")));
        assert_eq!(notes(&mut b), notes(&mut a));
        a.call("history.undo", &json!({})).unwrap();
        submit(&mut a, &mut b, 3);
        assert_eq!(notes(&mut b), json!(format!("{original}🙂")));
        assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
    }
}

// regressions/issue-live-undo-unsaved
#[test]
fn what_the_room_answers_leaves_a_table_undone_to_its_file_saved() {
    let mut made = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    made.call("record.add", &json!({"tableId":1, "values":{"title":"first"}})).unwrap();
    let mut doc = TableDocument::open("Tasks.ktable", &made.saved_bytes().unwrap()).unwrap();
    let record = doc.file().kdm_state().objects_of_type("Record")[0].clone();
    apply(&mut doc, LiveRequest::Start(0));
    // A comment and its undo, both made before the room answered the first.
    doc.execute("comment.add", json!({"anchor":{"ids":[format!("record:{record}")]}, "body":"Look", "author":"user:ada"})).unwrap();
    let first = LiveRequest::Export.through(|wire| doc.export_changes(wire), str::to_owned).unwrap();
    assert!(doc.dirty());
    doc.execute("edit.undo", json!({})).unwrap();
    assert!(!doc.dirty(), "the table is what its file holds");
    apply(&mut doc, LiveRequest::Accept(1, first));
    assert!(!doc.dirty(), "the answer changed nothing");
    let second = LiveRequest::Export.through(|wire| doc.export_changes(wire), str::to_owned).unwrap();
    apply(&mut doc, LiveRequest::Accept(2, second));
    assert!(!doc.dirty());
}

#[test]
fn live_editing_open_draft_keeps_intervening_characters() {
    let mut a = TableDocument::create("Draft.ktable", 0, 0).unwrap();
    let row = a.call("record.add", &json!({"tableId":1,"values":{"title":"draft","notes":"abcd"}})).unwrap()["result"]["id"].clone();
    let mut b = TableDocument::open_with_kdm_state("Draft.ktable", &a.saved_bytes().unwrap(), &a.snapshot().unwrap(), &[]).unwrap();
    for doc in [&mut a, &mut b] {
        apply(doc, LiveRequest::Start(0));
    }
    b.call("record.set", &json!({"tableId":1,"recordId":row,"values":{"notes":"!ab中cd?"}})).unwrap();
    submit(&mut b, &mut a, 1);
    // The textarea stayed in composition, replacing the original b and c.
    a.execute("record.set", json!({"tableId":1,"recordId":row,"textBase":{"notes":"abcd"},"values":{"notes":"a🙂d"}})).unwrap();
    assert_eq!(notes(&mut a), json!("!a🙂中d?"));
    submit(&mut a, &mut b, 2);
    assert_eq!(notes(&mut a), notes(&mut b));
    a.call("history.undo", &json!({})).unwrap();
    submit(&mut a, &mut b, 3);
    assert_eq!(notes(&mut b), json!("!ab中cd?"));
}
