//! Explicit call context (kition-sdk `KitDocument::editor_state`, `set_context`; Kit Process
//! Protocol section 7a): the editor state, taken and put back without an edit.
//!
//! A table file's only editor state is **what its picture shows** (`preview.show`, the editor's):
//! a table, a view, or a dashboard. No command reads it: every command names its table, view,
//! field and record by id in its own parameters, and `file.render` draws the object its call
//! names. There is no selection and no time. So a call's context is refused, each in one sentence
//! naming the one way: a run's `target` or a step's `at.part` ([`PART_REFUSED`]), a step's `on`
//! ([`ON_REFUSED`]) and `at.time`.

use kition_kit::CallContext;
use kition_table_picture::Shown;
use serde_json::{Value, json};

use crate::TableDocument;

/// What [`kition_kit::KitDocument::inspect`] says of the editor rather than of the file, as JSON
/// Pointers: nothing. What the picture shows is not in `inspect()`.
pub const EDITOR_STATE: &[&str] = &[];

/// The command whose work is moving the picture: it keeps its effect for an agent too.
pub const MOVES_THE_EDITOR: &str = "preview.show";

/// Why a run's `target` or a step's `at.part` is refused.
pub const PART_REFUSED: &str =
    "a table command names its table or view in its own parameters (`table`, `view`, `id`), so `target` and `at.part` are not taken: leave them out";

/// Why a step's `on` is refused.
pub const ON_REFUSED: &str =
    "a table command names the objects it acts on in its own parameters (`id`, `ids`, `records[].id`), so `on` is not taken: leave it out";

impl TableDocument {
    /// The editor state: what the picture shows.
    pub(crate) fn editor_snapshot(&self) -> Value {
        json!({ "table": self.shown.table, "view": self.shown.view, "dashboard": self.shown.dashboard })
    }

    /// Puts back what [`Self::editor_snapshot`] answered; a table, view or dashboard gone since
    /// shows what the editor opens. No edit.
    pub(crate) fn put_back(&mut self, saved: &Value) -> Result<(), String> {
        let state = saved
            .as_object()
            .filter(|state| state.keys().all(|key| matches!(key.as_str(), "table" | "view" | "dashboard")))
            .ok_or_else(|| format!("{saved} is not the editor state this kit answered"))?;
        let number = |key: &str| state.get(key).and_then(Value::as_i64);
        let dashboard = state.get("dashboard").and_then(Value::as_str).map(str::to_owned);
        let shown = Shown { table: number("table"), view: number("view"), dashboard, ..Shown::default() };
        let exists = kition_table_picture::draw(&self.file, &shown, None).is_ok();
        self.shown = if exists { shown } else { Shown::default() };
        Ok(())
    }

    /// A call's context: a table file keeps no current part, selection or time a command reads,
    /// so each is refused in one sentence naming the one way (one way per thing, R3): a command
    /// names its table, view, field and record by id in its own parameters.
    pub(crate) fn set_call_context(&mut self, context: &CallContext) -> Result<(), String> {
        if context.time.is_some() {
            return Err("a table file has no timeline: `at.time` is not taken".into());
        }
        if context.part.as_ref().is_some_and(|part| !part.is_null()) {
            return Err(PART_REFUSED.into());
        }
        if !context.on.is_empty() {
            return Err(ON_REFUSED.into());
        }
        Ok(())
    }
}
