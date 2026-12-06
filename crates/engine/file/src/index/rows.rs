//! The rows an [`super::Index`] holds: what the relational tables held, by integer id.

use kition_kdm::ObjectId;

use crate::kdm::times::Times;
use crate::source::Field;

/// A live table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub id: i64,
    pub object: ObjectId,
    pub name: String,
    pub title: String,
    pub description: String,
    /// Compact JSON; `{}` when unset.
    pub meta_json: String,
    /// The table's primary field, when it names a live field.
    pub primary_field: Option<i64>,
    /// 1-based, following the base's list.
    pub position: i64,
    pub times: Times,
}

/// A live field, with its options naming tables and fields by integer id (the relational form,
/// [`crate::kdm::options::options_from_kdm`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldRow {
    pub object: ObjectId,
    /// The field as the API reads it; its `order` is its position.
    pub field: Field,
    /// The options as compact JSON text; `{}` when unset.
    pub options_json: String,
    /// Compact JSON; `{}` when unset.
    pub meta_json: String,
}

impl FieldRow {
    pub fn id(&self) -> i64 {
        self.field.id
    }
}

/// A live view. Its configuration is read from the replica
/// ([`crate::kdm::view_store::assemble`]), not kept here.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    pub id: i64,
    pub object: ObjectId,
    pub table: i64,
    pub title: String,
    pub view_type: String,
    pub locked: bool,
    /// 1-based, following the table's list.
    pub position: i64,
    pub times: Times,
}

/// A live record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordRow {
    pub id: i64,
    /// The record's object id, its `row_key`.
    pub key: ObjectId,
    pub table: i64,
    /// 1-based, following the table's list.
    pub position: i64,
    /// Unix milliseconds; 0 when the record has none.
    pub created_at: i64,
    /// Unix milliseconds; its `created_at` when the record has none.
    pub updated_at: i64,
    pub created_by: String,
    /// Its stored cells by field name, then its derived values: compact JSON text, as
    /// `values_json` held it.
    pub values: String,
}

/// A link readers show, between live records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRow {
    pub id: i64,
    pub object: ObjectId,
    pub from_table: i64,
    pub from: i64,
    pub field: i64,
    pub to_table: i64,
    pub to: i64,
}
