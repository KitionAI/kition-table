//! The words a file or a copied cell says a checkbox with, read in one place: both imports take the
//! same ones, and a paste into the grid unchecks a box for the same ones
//! (`web/src/editor/table/lib/tableEditorShared.tsx`; both are tested by `tests/checkbox_words.json`).

/// What `text` says of a checkbox, case and the spaces around it ignored; `None` when it says
/// neither yes nor no.
pub fn checkbox_word(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "true" | "yes" | "y" | "1" | "x" | "on" | "checked" | "是" | "✓" | "✔" | "☑" => Some(true),
        "false" | "no" | "n" | "0" | "off" | "unchecked" | "否" | "✗" | "✘" | "☐" => Some(false),
        _ => None,
    }
}
