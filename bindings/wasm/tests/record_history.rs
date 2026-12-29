//! A record's history survives closing the document (feature `table.records.history-kept`): the
//! file holds no history (data model 7.3), and nothing holds the changes before the session: the
//! host keeps a snapshot per checkpoint (Kit UI protocol 7m), and `record.history` tells what came
//! before the session from the differences between consecutive checkpoints, at the later one's
//! time and by its author. Nothing is stored for it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine;
use kition_table_file::kdm::changes::STORED_HISTORY_POINTS;
use kition_table_kit::{KitDocument, Origin, TableDocument};
use serde_json::{Value, json};

const FILE: &str = "Plan.ktable";

thread_local! {
    /// The title field's id in the file `saved_file` made.
    static TITLE: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn run(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|err| panic!("{command} {params}: {err}"))["result"].clone()
}

fn history(doc: &mut TableDocument, record: i64, checkpoints: Option<Value>) -> Vec<Value> {
    let mut params = json!({ "tableId": 1, "recordId": record });
    if let Some(checkpoints) = checkpoints {
        params["checkpoints"] = checkpoints;
    }
    run(doc, "record.history", params)["items"].as_array().cloned().unwrap_or_default()
}

/// The updates of the title (the primary field) in `items`, as `(before, after, actor, time)`.
fn title_updates(items: &[Value]) -> Vec<(Value, Value, String, i64)> {
    items
        .iter()
        .filter(|entry| entry["action"] == "update" && entry["fieldId"] == TITLE.with(|title| title.get()))
        .map(|entry| {
            (
                entry["before"].clone(),
                entry["after"].clone(),
                entry["actor"].as_str().unwrap_or_default().to_owned(),
                entry["createdAt"].as_i64().unwrap_or(-1),
            )
        })
        .collect()
}

/// Sets the title of `record` as the agent `helper`, in the form an agent writes.
fn set_as_agent(doc: &mut TableDocument, record: i64, title: &str) -> Result<Value, String> {
    let page = run(doc, "record.list", json!({ "tableId": 1 }));
    let row = page["items"].as_array().unwrap().iter().find(|item| item["id"] == record).unwrap()["rowKey"].as_str().unwrap().to_owned();
    let read = doc.inspect().unwrap();
    let fields = read["tables"][0]["fields"].as_array().unwrap();
    let field = fields.iter().find(|field| field["name"] == "title").unwrap()["id"].as_str().unwrap().to_owned();
    let params = json!({ "records": [{ "id": format!("record:{row}"), "values": { field: title } }] });
    doc.execute_as("record.set", params, &Origin::agent("helper"))
}

/// A saved file with one record ("Draft"), opened alone: the person's session starts at its
/// content. Answers the file, the record and the host's checkpoint of that save (time 100).
fn saved_file() -> (Vec<u8>, i64, Value) {
    let mut doc = TableDocument::create(FILE, 0, 0).unwrap();
    let record = run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "Draft" } }))["id"].as_i64().unwrap();
    let title = run(&mut doc, "file.get", json!({}))["tables"][0]["primaryField"].as_i64().unwrap();
    TITLE.with(|cell| cell.set(title));
    (doc.saved_bytes().unwrap(), record, checkpoint(&doc, 100, None))
}

/// A checkpoint as the host lists it and reads it (`host/checkpointRead`), at `doc`'s version
/// and with its snapshot: what the editor passes to `record.history`.
fn checkpoint(doc: &TableDocument, time: i64, author: Option<&str>) -> Value {
    let base64 = &base64::engine::general_purpose::STANDARD;
    let mut point = json!({ "version": base64.encode(doc.version()), "time": time, "snapshot": base64.encode(doc.snapshot().unwrap()) });
    if let Some(author) = author {
        point["author"] = json!(author);
    }
    point
}

/// Saved as a host saves, with the KDM state taken with the file; answers both.
fn host_save(doc: &mut TableDocument) -> (Vec<u8>, Vec<u8>) {
    let saved = doc.saved_bytes().unwrap();
    doc.mark_saved();
    (saved, doc.snapshot().unwrap())
}

#[test]
fn a_record_keeps_its_history_and_author_through_the_stored_kdm_state() {
    let (bytes, record, created) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "Reviewed" } }));
    let session = title_updates(&history(&mut doc, record, None));
    assert_eq!(session.len(), 1, "{session:?}");
    let author = session[0].2.clone();
    assert!(!author.is_empty(), "the session names its author");
    let (saved, stored) = host_save(&mut doc);
    // The host's checkpoint of that save, by the person who saved.
    let reviewed = checkpoint(&doc, 200, Some(&author));
    // The file alone holds no history: only the content.
    let mut alone = TableDocument::open(FILE, &saved).unwrap();
    assert!(title_updates(&history(&mut alone, record, None)).is_empty(), "a file opened alone has no history before its session");
    // Opened with the stored KDM state, without checkpoints: nothing tells what came before. The
    // stored snapshot holds the state and its version, not the changes that led there (data model
    // 7.3, 7.4): the reopened session's change log starts empty at its start, so what came before
    // it is told by checkpoints alone. A host that keeps the KDM state but no checkpoints shows the
    // session's history only, and the editor says so (`drawer.historySessionOnly`).
    let mut reopened = TableDocument::open_with_kdm_state(FILE, &saved, &stored, &[]).unwrap();
    assert!(title_updates(&history(&mut reopened, record, None)).is_empty(), "no checkpoint, no history before the session");
    // With the host's checkpoints: the change between them, by the later one's author and at its time.
    let checkpoints = json!([created, reviewed]);
    let kept = title_updates(&history(&mut reopened, record, Some(checkpoints.clone())));
    assert_eq!(kept, vec![(json!("Draft"), json!("Reviewed"), author.clone(), 200)], "the checkpoints tell the change and its author");
    // The session's own changes come first, then the stored ones.
    run(&mut reopened, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "Final" } }));
    let both = title_updates(&history(&mut reopened, record, Some(checkpoints)));
    assert_eq!(both.iter().map(|(_, after, ..)| after.clone()).collect::<Vec<_>>(), vec![json!("Final"), json!("Reviewed")], "{both:?}");
}

#[test]
fn two_sessions_saved_and_reopened_keep_both_edits_and_their_authors() {
    let (bytes, record, created) = saved_file();
    let mut first = TableDocument::open(FILE, &bytes).unwrap();
    run(&mut first, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "By the person" } }));
    let person = title_updates(&history(&mut first, record, None))[0].2.clone();
    let (saved, stored) = host_save(&mut first);
    let by_person = checkpoint(&first, 1_000, Some(&person));
    let mut second = TableDocument::open_with_kdm_state(FILE, &saved, &stored, &[]).unwrap();
    set_as_agent(&mut second, record, "By the agent").unwrap();
    let (saved, stored) = host_save(&mut second);
    // The host's checkpoint after the agent's run names the agent.
    let by_agent = checkpoint(&second, 2_000, Some("helper"));
    let mut third = TableDocument::open_with_kdm_state(FILE, &saved, &stored, &[]).unwrap();
    assert_eq!(
        title_updates(&history(&mut third, record, Some(json!([created, by_person, by_agent])))),
        vec![(json!("By the person"), json!("By the agent"), "helper".to_owned(), 2_000), (json!("Draft"), json!("By the person"), person, 1_000)],
        "newest first, both edits with their checkpoints' authors and times, back to the first checkpoint"
    );
}

#[test]
fn a_checkpoint_dates_the_changes_it_holds() {
    let (bytes, record, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let opened = checkpoint(&doc, 500, None);
    run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "By the person" } }));
    let person = title_updates(&history(&mut doc, record, None))[0].2.clone();
    // The host's checkpoint at the first save.
    doc.saved_bytes().unwrap();
    doc.mark_saved();
    let first_save = checkpoint(&doc, 1_000, Some(&person));
    set_as_agent(&mut doc, record, "By the agent").unwrap();
    let (saved, stored) = host_save(&mut doc);
    let mut reopened = TableDocument::open_with_kdm_state(FILE, &saved, &stored, &[]).unwrap();
    let dated = title_updates(&history(&mut reopened, record, Some(json!([opened, first_save]))));
    // After the newest checkpoint no checkpoint dates the change, nor names who made it.
    assert_eq!(
        dated,
        vec![(json!("By the person"), json!("By the agent"), String::new(), 0), (json!("Draft"), json!("By the person"), person, 1_000)],
        "newest first, each at the time and by the author of the checkpoint after it"
    );
    // A checkpoint that is no version is refused.
    assert!(reopened.execute("record.history", json!({ "tableId": 1, "recordId": record, "checkpoints": [{ "version": "not base64!" }] })).is_err());
}

/// Every entry of `items` as `(action, before title, after title, actor, time)`: the title of a
/// creation or deletion is the one its values name.
fn entries(items: &[Value]) -> Vec<(String, Value, Value, String, i64)> {
    let title = |value: &Value| if value.is_object() { value["title"].clone() } else { value.clone() };
    items
        .iter()
        .map(|entry| {
            (
                entry["action"].as_str().unwrap_or_default().to_owned(),
                title(&entry["before"]),
                title(&entry["after"]),
                entry["actor"].as_str().unwrap_or_default().to_owned(),
                entry["createdAt"].as_i64().unwrap_or(-1),
            )
        })
        .collect()
}

/// The id of the record titled `title` in `doc`'s first table.
fn record_titled(doc: &mut TableDocument, title: &str) -> i64 {
    let page = run(doc, "record.list", json!({ "tableId": 1 }));
    page["items"].as_array().unwrap().iter().find(|record| record["values"]["title"] == title).unwrap_or_else(|| panic!("no record {title}: {page}"))
        ["id"]
        .as_i64()
        .unwrap()
}

/// `doc` reopened as a host reopens it after a save: its file and its stored KDM state.
fn reopen(doc: &mut TableDocument) -> TableDocument {
    let (saved, stored) = host_save(doc);
    TableDocument::open_with_kdm_state(FILE, &saved, &stored, &[]).unwrap()
}

#[test]
fn a_record_deleted_and_brought_back_shows_its_creation_and_deletion_at_their_checkpoints() {
    let (bytes, _, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let opened = checkpoint(&doc, 100, Some("ann"));
    let made = run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "New" } }))["id"].as_i64().unwrap();
    let created = checkpoint(&doc, 200, Some("bob"));
    run(&mut doc, "record.delete", json!({ "tableId": 1, "recordId": made }));
    let deleted = checkpoint(&doc, 300, Some("cy"));
    assert!(doc.undo().unwrap().0, "the deletion is undone");
    let back = checkpoint(&doc, 400, Some("dee"));
    let mut reopened = reopen(&mut doc);
    let record = record_titled(&mut reopened, "New");
    assert_eq!(
        entries(&history(&mut reopened, record, Some(json!([opened, created, deleted, back])))),
        vec![
            ("create".to_owned(), Value::Null, json!("New"), "dee".to_owned(), 400),
            ("delete".to_owned(), json!("New"), Value::Null, "cy".to_owned(), 300),
            ("create".to_owned(), Value::Null, json!("New"), "bob".to_owned(), 200),
        ],
        "newest first: each creation and deletion at the time and by the author of the checkpoint after it"
    );
}

#[test]
fn several_edits_between_two_checkpoints_show_as_one_by_that_stretch_s_checkpoint() {
    let (bytes, record, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let first = checkpoint(&doc, 100, Some("ann"));
    // Another record changes in the stretches before and after the record's own.
    let other = run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "Other" } }))["id"].as_i64().unwrap();
    let second = checkpoint(&doc, 200, Some("bob"));
    for title in ["A", "B", "C"] {
        run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": title } }));
    }
    let third = checkpoint(&doc, 300, Some("cy"));
    run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": other, "values": { "title": "Other, edited" } }));
    let fourth = checkpoint(&doc, 400, Some("dee"));
    let mut reopened = reopen(&mut doc);
    let record = record_titled(&mut reopened, "C");
    assert_eq!(
        entries(&history(&mut reopened, record, Some(json!([first, second, third, fourth])))),
        vec![("update".to_owned(), json!("Draft"), json!("C"), "cy".to_owned(), 300)],
        "three edits between two checkpoints are one entry, at the time and by the author of the checkpoint that ends their stretch, not another's"
    );
}

#[test]
fn only_the_newest_checkpoints_are_read() {
    let (bytes, record, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let count = STORED_HISTORY_POINTS + 2;
    let mut points = Vec::new();
    for n in 0..count {
        run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": format!("v{n}") } }));
        points.push(checkpoint(&doc, 1_000 + i64::try_from(n).unwrap(), Some("ann")));
    }
    let mut reopened = reopen(&mut doc);
    let record = record_titled(&mut reopened, &format!("v{}", count - 1));
    // The newest STORED_HISTORY_POINTS are read: the first two checkpoints are not.
    let expected: Vec<(Value, Value, String, i64)> = (3..count)
        .rev()
        .map(|n| (json!(format!("v{}", n - 1)), json!(format!("v{n}")), "ann".to_owned(), 1_000 + i64::try_from(n).unwrap()))
        .collect();
    assert_eq!(title_updates(&history(&mut reopened, record, Some(Value::Array(points)))), expected);
}

#[test]
fn checkpoints_without_a_snapshot_or_taken_in_this_session_are_skipped_and_the_session_keeps_its_authors() {
    let (bytes, record, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let first = checkpoint(&doc, 100, Some("ann"));
    run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "One" } }));
    // A checkpoint listed without its snapshot (the host could not read it) tells nothing.
    let mut unread = checkpoint(&doc, 200, Some("bob"));
    unread.as_object_mut().unwrap().remove("snapshot");
    run(&mut doc, "record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "Two" } }));
    let third = checkpoint(&doc, 300, Some("cy"));
    let mut reopened = reopen(&mut doc);
    let record = record_titled(&mut reopened, "Two");
    // In this session, after the newest checkpoint before it, an agent edits the record; the host
    // then records a checkpoint of this session.
    set_as_agent(&mut reopened, record, "Three").unwrap();
    let in_session = checkpoint(&reopened, 400, Some("dee"));
    let told = title_updates(&history(&mut reopened, record, Some(json!([first, unread, third.clone(), third, in_session]))));
    assert_eq!(told.len(), 2, "{told:?}");
    let (before, after, actor, time) = told[0].clone();
    assert_eq!((before, after, actor), (json!("Two"), json!("Three"), "agent:helper".to_owned()), "the session's own edit keeps its author");
    assert!(time > 1_000_000_000_000, "and the time it was made, not a checkpoint's: {time}");
    assert_eq!(
        told[1],
        (json!("Draft"), json!("Two"), "cy".to_owned(), 300),
        "the checkpoint without a snapshot is passed over, the repeated one counts once, the session's own is not read"
    );
}

#[test]
fn a_checkpoint_of_another_document_is_refused() {
    let (bytes, record, created) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let other = TableDocument::create(FILE, 0, 0).unwrap();
    let foreign = checkpoint(&other, 200, Some("bob"));
    assert!(
        doc.execute("record.history", json!({ "tableId": 1, "recordId": record, "checkpoints": [created, foreign] })).is_err(),
        "another document's snapshot is no checkpoint of this one"
    );
}

/// An agent acts for the person the host serves (origin `agent`, principal `person:local`): its
/// change is told as the agent's (`agent:local`), as its comments are, not as the person's.
#[test]
fn an_agents_change_is_the_agents_not_the_persons() {
    let (bytes, _, _) = saved_file();
    let mut doc = TableDocument::open(FILE, &bytes).unwrap();
    let read = doc.inspect().unwrap()["tables"][0].clone();
    let title = read["fields"].as_array().unwrap().iter().find(|field| field["name"] == "title").unwrap()["id"].as_str().unwrap().to_owned();
    let agent = Origin::agent("person:local");
    let added = doc.execute_as("record.add", json!({ "table": read["id"], "records": [{ "values": { &title: "New" } }] }), &agent).unwrap();
    let id = added["ids"][0].as_str().map(str::to_owned).unwrap_or_else(|| panic!("{added}"));
    doc.execute_as("record.set", json!({ "records": [{ "id": id, "values": { &title: "Newer" } }] }), &agent).unwrap();
    let told = doc.execute_as("record.history", json!({ "id": id }), &agent).unwrap();
    let who: Vec<(&str, &str)> = told["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("{told}"))
        .iter()
        .map(|entry| (entry["action"].as_str().unwrap(), entry["actor"].as_str().unwrap()))
        .collect();
    assert_eq!(who, [("update", "agent:local"), ("create", "agent:local")]);
    // The person's own stays theirs.
    let record = record_titled(&mut doc, "Newer");
    doc.execute_as("record.set", json!({ "tableId": 1, "recordId": record, "values": { "title": "Mine" } }), &Origin::person("person:local"))
        .unwrap();
    let updates = title_updates(&history(&mut doc, record, None));
    assert_eq!(updates.iter().map(|(_, _, actor, _)| actor.as_str()).collect::<Vec<_>>(), ["person:local", "agent:local"]);
}

// regressions/issue-created-by-local
/// A record that a command adds is by `person:local` where the session names no person; a record
/// another session wrote keeps the name it has.
#[test]
fn a_person_nobody_named_is_the_local_person() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/basic.ktable");
    let mut doc = TableDocument::open(FILE, &std::fs::read(file).unwrap()).unwrap();
    let created_by = |doc: &TableDocument| -> Vec<String> {
        let state = doc.file().kdm_state();
        let table = &state.objects_of_type("Table")[0];
        let records = state.list(table, "records").unwrap();
        records.iter().map(|item| state.get(item, "createdBy").unwrap().as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(created_by(&doc), ["kit", "kit"], "in the table's order; the two records of the sample keep the name they have");
    run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "Mine" } }));
    let add = json!({ "tableId": 1, "values": { "title": "Ann's" } });
    doc.execute_as("record.add", add, &Origin::person("person:ann")).unwrap();
    let add = json!({ "tableId": 1, "values": { "title": "Of one who is called so" } });
    doc.execute_as("record.add", add, &Origin::person("kit")).unwrap();
    let expected = ["kit", "kit", "person:local", "person:ann", "kit"];
    assert_eq!(created_by(&doc), expected);
    assert_eq!(created_by(&TableDocument::open(FILE, &doc.saved_bytes().unwrap()).unwrap()), expected, "and so in the file");
}
