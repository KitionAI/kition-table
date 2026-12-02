//! The same public replica port used by the generated web document.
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
        let mut b = TableDocument::open_with_replica("Text.ktable", &a.saved_bytes().unwrap(), &a.snapshot().unwrap(), &[]).unwrap();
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
