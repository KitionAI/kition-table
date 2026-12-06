//! The `.ktable` table document.
//!
//! A `.ktable` file is the Kition document file ([`container`], KitModel M25 to M27): a ZIP whose
//! `content.json` is the table document's KDM content (its tables, fields, views, view
//! configuration, records and record links), with no history. A [`TableFile`] is a document open
//! for editing, held in memory: the replica, and its relational projection in an in-memory SQLite
//! database. Attachments are assets the host keeps, which records name by hash (see [`assets`]);
//! blobs the session holds ([`blobs`]) are what `attachment.add` still writes for a caller
//! without a host, and a file saved with them is a package carrying their bytes. Every timestamp
//! is Unix milliseconds.

pub mod assets;
pub mod blobs;
mod bulk;
pub mod collate;
mod computed;
pub mod container;
mod content;
mod dashboards;
mod file;
mod history;
pub mod identity;
pub mod ids;
pub mod index;
mod json;
pub mod kdm;
mod links;
mod schema;
pub mod session;
mod source;
mod view_config;

pub use blobs::{Blob, BlobInfo};
pub use bulk::{BulkCopyResult, BulkDeleteResult};
pub use computed::formula_references;
pub use dashboards::Dashboard;
pub use file::{CreateOptions, FORMAT, FORMAT_VERSION, Info, SCHEMA_VERSION, TableFile};
pub use history::{HistoryAction, HistoryEntry};
pub use json::internal_name;
pub use kdm::changes::{RecordChange, RecordChanges};
pub use kdm::commit::ReplicaImport;
pub use kdm::ops::{CellEdit, CreateAt, TableOp};
pub use kdm::project::TableChange;
pub use links::LinkRef;
pub use session::Session;
pub use source::{
    Attachment, AttachmentSpec, FIELD_TYPES, Field, FieldPatch, FieldSpec, ObjectKind, Record, Table, TablePatch, TableSpec, VIEW_TYPES, View,
    ViewPatch, ViewSpec,
};
pub use view_config::{FilterRule, FilterTree, FilterTreeChild, ViewField, ViewFieldPatch, ViewGroup, ViewSort};

#[derive(Debug, thiserror::Error)]
pub enum TableFileError {
    /// Worded like the legacy driver's message, which API responses expose.
    #[error("sql: no rows in result set")]
    NotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("invalid filter tree: {0}")]
    InvalidFilterTree(String),
    #[error("kdm: {0}")]
    Kdm(String),
    /// The handle refuses every write.
    #[error("ktable file is read-only: {0}")]
    ReadOnly(String),
    #[error(transparent)]
    Sql(rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl From<rusqlite::Error> for TableFileError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::QueryReturnedNoRows => TableFileError::NotFound,
            other => TableFileError::Sql(other),
        }
    }
}

impl From<kition_kdm::KdmError> for TableFileError {
    fn from(error: kition_kdm::KdmError) -> Self {
        TableFileError::Kdm(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, TableFileError>;

impl TableFileError {
    pub fn invalid(message: impl Into<String>) -> Self {
        TableFileError::Invalid(message.into())
    }
}
