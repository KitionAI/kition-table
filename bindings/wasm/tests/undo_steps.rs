//! What an undo leaves: nothing unsaved when the table is again what its file holds (engine contract
//! E4), whoever's step was taken back, and a host's change, which is no step of the person's.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_table_kit::{KitDocument, Origin, TableDocument};
use serde_json::{Value, json};

/// A table with one record "One", its integer id, and the ids an agent names it and the title field by.
struct Tasks {
    doc: TableDocument,
    row: i64,
    record: String,
    title: String,
}

impl Tasks {
    fn new() -> Self {
        let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
        let made = doc.execute("record.add", json!({ "tableId": 1, "values": { "title": "One" } })).unwrap();
        let row = made["result"]["id"].as_i64().unwrap();
        let ids = doc.collaboration_ids(&json!({ "tableId": 1, "recordIds": [row] })).unwrap();
        let record = format!("record:{}", ids["records"][0][1].as_str().unwrap());
        let field = ids["fields"].as_array().unwrap().iter().find(|field| field[2] == "title").unwrap();
        let title = format!("field:{}", field[1].as_str().unwrap());
        // Opened as a host opens it, with nothing to undo.
        let doc = TableDocument::open("Tasks.ktable", &doc.saved_bytes().unwrap()).unwrap();
        Self { doc, row, record, title }
    }

    fn agent_names_it(&mut self, title: &str) {
        let params = json!({ "records": [{ "id": self.record, "values": { self.title.as_str(): title } }] });
        self.doc.execute_as("record.set", params, &Origin::agent("ada")).unwrap();
    }

    fn write(&mut self, field: &str, text: &str, by: &Origin) {
        let row = self.values()["id"].clone();
        self.doc.execute_as("record.set", json!({ "tableId": 1, "recordId": row, "values": { field: text } }), by).unwrap();
    }

    fn values(&mut self) -> Value {
        self.doc.execute("record.list", json!({ "tableId": 1 })).unwrap()["result"]["items"][0].clone()
    }

    fn value(&mut self, field: &str) -> Value {
        self.values()["values"][field].clone()
    }

    fn step(&mut self, command: &str, scope: &str) -> bool {
        let answer = self.doc.execute(command, json!({ "scope": scope })).unwrap();
        let done = if answer["done"].is_boolean() { &answer["done"] } else { &answer["result"]["done"] };
        done.as_bool().unwrap_or_else(|| panic!("{command}: {answer}"))
    }

    fn save(&mut self) {
        self.doc.save(None).unwrap();
        self.doc.mark_saved();
        assert!(!self.doc.dirty());
    }
}

// regressions/issue-failed-run-undo
#[test]
fn an_undo_back_to_the_save_leaves_nothing_unsaved_whoever_s_step_it_was() {
    let mut tasks = Tasks::new();
    assert!(tasks.row > 0 && !tasks.doc.dirty());
    tasks.agent_names_it("Two");
    assert!(tasks.doc.dirty());
    assert!(tasks.step("edit.undo", "agent"));
    assert!(!tasks.doc.dirty(), "the table is what its file holds");
    assert!(tasks.step("edit.redo", "agent"));
    assert!(tasks.doc.dirty());
    tasks.save();

    // A step that is taken back, as a failed run is: the one before it is still the agent's to undo.
    tasks.agent_names_it("Three");
    assert!(tasks.step("edit.undo", "agent"));
    assert!(!tasks.doc.dirty());
    assert_eq!(tasks.value("title"), "Two");
    assert!(tasks.step("edit.undo", "agent"), "the step before the save");
    assert_eq!(tasks.value("title"), "One");
    assert!(tasks.doc.dirty(), "the file holds what was undone");
    assert!(tasks.step("edit.redo", "agent"));
    assert!(!tasks.doc.dirty());

    // Among the person's own steps, on either side of the save.
    tasks.write("notes", "By the person", &Origin::person("bo"));
    tasks.agent_names_it("Three");
    assert!(tasks.step("edit.undo", "person"));
    assert!(tasks.doc.dirty(), "the agent's step is not in the file");
    assert!(tasks.step("edit.undo", "agent"));
    assert!(!tasks.doc.dirty());
    assert!(tasks.step("edit.redo", "person"));
    assert!(tasks.doc.dirty());
    assert_eq!(tasks.value("notes"), "By the person");
}

// regressions/issue-peer-undo-unsaved
#[test]
fn an_edit_of_another_person_and_its_undo_leave_nothing_unsaved() {
    let tasks = Tasks::new();
    let state = tasks.doc.snapshot().unwrap();
    let mut theirs = TableDocument::open_with_kdm_state("Tasks.ktable", &tasks.doc.saved_bytes().unwrap(), &state, &[]).unwrap();
    let mut doc = TableDocument::open_with_kdm_state("Tasks.ktable", &tasks.doc.saved_bytes().unwrap(), &state, &[]).unwrap();
    theirs.execute("record.set", json!({ "tableId": 1, "recordId": tasks.row, "values": { "title": "Theirs" } })).unwrap();
    doc.import_changes(&theirs.export_changes(&doc.version()).unwrap()).unwrap();
    assert!(doc.dirty(), "the file lacks what came in");
    theirs.execute("edit.undo", json!({})).unwrap();
    doc.import_changes(&theirs.export_changes(&doc.version()).unwrap()).unwrap();
    let mut tasks = Tasks { doc, ..tasks };
    assert_eq!(tasks.value("title"), "One");
    assert!(!tasks.doc.dirty(), "the table is what its file holds");
}

// regressions/issue-failed-run-undo
#[test]
fn a_save_that_failed_leaves_the_file_as_it_was() {
    let person = Origin::person("bo");
    let mut tasks = Tasks::new();
    let file = tasks.doc.saved_bytes().unwrap();
    let mut tasks = Tasks { doc: TableDocument::open("Tasks.ktable", &file).unwrap(), ..tasks };
    tasks.write("title", "Mine", &person);
    tasks.doc.save(None).unwrap();
    tasks.doc.save_dropped();
    assert!(tasks.doc.dirty());
    assert!(tasks.step("edit.undo", "person"));
    assert!(!tasks.doc.dirty(), "the file holds One");

    // Another program writes the file, and it is read again: it does not hold what the failed save gave.
    let row = tasks.values()["id"].clone();
    let written = |title: &str, bytes: &[u8]| {
        let mut other = TableDocument::open("Tasks.ktable", bytes).unwrap();
        other.execute("record.set", json!({ "tableId": 1, "recordId": row, "values": { "title": title } })).unwrap();
        let bytes = other.saved_bytes().unwrap();
        (TableDocument::open("Tasks.ktable", &bytes).unwrap(), bytes)
    };
    let (fresh, file) = written("Theirs", &file);
    assert!(tasks.doc.reconcile_reread(&fresh).unwrap());
    tasks.doc.mark_saved();
    assert!(!tasks.doc.dirty(), "the table is the file read again");
    tasks.write("title", "Mine", &person);
    assert!(tasks.doc.dirty());
    assert!(tasks.step("edit.undo", "person"));
    assert_eq!(tasks.value("title"), "Theirs");
    assert!(!tasks.doc.dirty());

    // Beside a change of one's own the file is not taken in; and an undo of a step the file holds, after
    // the file was read again, leaves something to save.
    let (fresh, _) = written("Theirs again", &file);
    tasks.write("notes", "My own", &person);
    assert!(!tasks.doc.reconcile_reread(&fresh).unwrap());
    assert!(tasks.doc.dirty());
    assert_eq!((tasks.value("title"), tasks.value("notes")), (json!("Theirs"), json!("My own")));
    let own = tasks.doc.save(None).unwrap();
    tasks.doc.mark_saved();
    let (fresh, _) = written("Theirs again", &own);
    assert!(tasks.doc.reconcile_reread(&fresh).unwrap());
    assert!(!tasks.doc.dirty());
    assert!(tasks.step("edit.undo", "person"));
    assert_eq!((tasks.value("title"), tasks.value("notes").as_str().unwrap_or_default()), (json!("Theirs again"), ""), "no notes again");
    assert!(tasks.doc.dirty(), "the file holds the notes");
}

// regressions/issue-host-change-in-person-undo
#[test]
fn a_host_s_change_is_no_step_of_the_person_s() {
    let mut tasks = Tasks::new();
    let host = Origin::system("workflow");
    tasks.write("notes", "From the workflow", &host);
    assert!(!tasks.doc.can_undo(), "the person has done nothing");
    assert!(!tasks.step("edit.undo", "person"));
    assert!(tasks.doc.dirty(), "the file lacks the host's change");

    tasks.write("title", "Mine", &Origin::person("bo"));
    tasks.write("notes", "Again", &host);
    assert!(tasks.step("edit.undo", "person"));
    assert_eq!((tasks.value("title"), tasks.value("notes")), (json!("One"), json!("Again")), "their own last step");
    assert!(!tasks.doc.can_undo());
    tasks.write("notes", "Once more", &host);
    assert!(tasks.doc.can_redo(), "a host's change keeps what can be redone");
    assert!(tasks.step("edit.redo", "person"));
    assert_eq!((tasks.value("title"), tasks.value("notes")), (json!("Mine"), json!("Once more")));
}
