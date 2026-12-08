//! Per-record change history.

use kition_time::Millis;
use serde::Serialize;
use serde_json::Value;

use crate::{Result, TableFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryAction {
    Create,
    Update,
    Delete,
    Duplicate,
    Link,
    Unlink,
}

impl HistoryAction {
    pub fn as_str(self) -> &'static str {
        match self {
            HistoryAction::Create => "create",
            HistoryAction::Update => "update",
            HistoryAction::Delete => "delete",
            HistoryAction::Duplicate => "duplicate",
            HistoryAction::Link => "link",
            HistoryAction::Unlink => "unlink",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub document_id: String,
    pub table_id: i64,
    pub record_id: i64,
    pub field_id: Option<i64>,
    pub action: String,
    pub before: Value,
    pub after: Value,
    pub actor: String,
    pub created_at: Millis,
}

pub(crate) fn parse_payload(raw: &str) -> Value {
    if raw.is_empty() || raw == "null" {
        return Value::Null;
    }
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

impl TableFile {
    /// Newest first; `limit <= 0` returns everything. Also returns the total. The session keeps
    /// the history of its own writes ([`crate::session::Session`]).
    pub fn list_record_history(&self, table_id: i64, record_id: i64, limit: i64, offset: i64) -> Result<(Vec<HistoryEntry>, i64)> {
        let (mut entries, total) = self.session.record_history(table_id, record_id, limit, offset)?;
        self.name_held_history(&mut entries)?;
        Ok((entries, total))
    }
}
