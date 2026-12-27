//! The words a cell says a checkbox with, and some that say neither yes nor no:
//! `checkbox_words.json`, which a paste into the editor's grid is tested by too
//! (`web/src/editor/table/canvas/editing.spec.ts`).
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use kition_table_file::checkbox_word;

#[test]
fn a_checkbox_is_read_from_the_words_of_the_list_and_from_no_other() {
    let words: BTreeMap<String, Vec<String>> = serde_json::from_str(include_str!("checkbox_words.json")).unwrap();
    for (says, value) in [("checked", Some(true)), ("unchecked", Some(false)), ("neither", None)] {
        for word in &words[says] {
            assert_eq!(checkbox_word(word), value, "{word}");
        }
    }
    assert_eq!(checkbox_word(""), None);
}
