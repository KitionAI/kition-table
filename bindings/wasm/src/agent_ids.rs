//! The one form an agent names a table file's objects in: `<type>:<id>` (`table:…`, `field:…`,
//! `view:…`, `record:…`, `dashboard:…`, `widget:…`), the `<id>` the KDM state's own object id (a
//! record's is its row key, a widget's its key). Every read an agent gets answers it, and every
//! parameter that names an object takes it and nothing else (no integer, no bare id, no title).
//! The editor's own path keeps the integers the file assigns on opening; they are converted here,
//! where an agent calls in.

use kition_table_file::{ObjectKind, TableFile};
use serde_json::Value;

/// What a typed id names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Table,
    Field,
    View,
    Record,
    Dashboard,
    Widget,
}

impl Kind {
    /// The word its ids start with.
    pub fn word(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Field => "field",
            Self::View => "view",
            Self::Record => "record",
            Self::Dashboard => "dashboard",
            Self::Widget => "widget",
        }
    }

    fn object(self) -> Option<ObjectKind> {
        match self {
            Self::Table => Some(ObjectKind::Table),
            Self::Field => Some(ObjectKind::Field),
            Self::View => Some(ObjectKind::View),
            Self::Record => Some(ObjectKind::Record),
            Self::Dashboard | Self::Widget => None,
        }
    }
}

/// `<type>:<id>`.
pub fn typed(kind: Kind, id: &str) -> String {
    format!("{}:{id}", kind.word())
}

/// The typed id of the object at the editor's integer `local`, or `null` when there is none.
pub fn of_local(file: &TableFile, kind: Kind, local: i64) -> Value {
    kind.object().and_then(|object| file.tool_id(object, local)).map_or(Value::Null, |id| Value::String(typed(kind, &id)))
}

/// The form of an id of `kind`, for messages.
pub fn form(kind: Kind) -> String {
    format!("`{}:<id>` as table_inspect lists it", kind.word())
}

/// The KDM state id inside a typed id of `kind`; `at` names the parameter in the refusal.
pub fn bare<'v>(kind: Kind, value: &'v Value, at: &str) -> Result<&'v str, String> {
    value
        .as_str()
        .and_then(|text| text.strip_prefix(kind.word()))
        .and_then(|rest| rest.strip_prefix(':'))
        .filter(|rest| !rest.is_empty())
        .ok_or_else(|| format!("`{at}` is {value}: a {} is named by its id, {}", kind.word(), form(kind)))
}

/// The editor's integer for the live object a typed id names.
pub fn local(file: &TableFile, kind: Kind, value: &Value, at: &str) -> Result<i64, String> {
    let id = bare(kind, value, at)?;
    let object = kind.object().ok_or_else(|| format!("`{at}`: a {} has no table", kind.word()))?;
    file.live_local_id(object, id).ok_or_else(|| format!("`{at}`: no {} has the id {value}; table_inspect lists the ids", kind.word()))
}

/// The table the live field, view or record at `local` belongs to.
pub fn owner(file: &TableFile, kind: Kind, local: i64) -> Option<i64> {
    kind.object().and_then(|object| file.owner_table(object, local))
}

/// Every table, field, view and record `params` names by a typed id, as a value or as a key (a
/// record's `values` are keyed by field id), first seen first, by that typed id: the id the guard
/// reads others' changes of the object by (the schema's `toolId`), also once it is deleted.
pub fn named(params: &Value) -> Vec<String> {
    fn take(text: &str, out: &mut Vec<String>) {
        for kind in [Kind::Table, Kind::Field, Kind::View, Kind::Record] {
            if text.strip_prefix(kind.word()).and_then(|rest| rest.strip_prefix(':')).is_some_and(|id| !id.is_empty())
                && !out.iter().any(|seen| seen == text)
            {
                out.push(text.to_owned());
            }
        }
    }
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(text) => take(text, out),
            Value::Array(items) => items.iter().for_each(|item| walk(item, out)),
            Value::Object(map) => {
                for (key, item) in map {
                    take(key, out);
                    walk(item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(params, &mut out);
    out
}
