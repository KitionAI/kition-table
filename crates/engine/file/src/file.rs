//! Creating and opening table documents: a session held in memory (the KDM state, its index
//! and what the session keeps beside them), read from and saved to a `.ktable` file's bytes
//! ([`crate::container`]).

use kition_kdm::{DocId, KdmState, ObjectId, Origin, Version};
use kition_time::{Millis, now_millis};
use serde_json::Value;

use crate::index::{Index, TableChange};
use crate::kdm::model::BASE;
use crate::kdm::model::{self, BaseSpec};
use crate::kdm::repair::RepairIndex;
use crate::kdm::{repair, schema};
use crate::session::Session;
use crate::{Result, TableFileError};

/// The file's format: `meta.json`'s `format` ([`crate::container::FORMAT`]).
pub const FORMAT: &str = crate::container::FORMAT;
/// The container version this build writes ([`crate::container::FORMAT_VERSION`]).
pub const FORMAT_VERSION: i64 = crate::container::FORMAT_VERSION as i64;
/// The session's own schema version; every timestamp is Unix milliseconds.
pub const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Default, Clone)]
pub struct CreateOptions {
    pub title: String,
    pub document_id: String,
    pub description: String,
    pub icon: String,
    pub color: String,
    pub meta_json: String,
    pub created_at: Option<Millis>,
    pub updated_at: Option<Millis>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub document_id: String,
    pub title: String,
    pub format: String,
    pub format_version: i64,
    pub schema_version: i64,
    pub created_at: Millis,
    pub updated_at: Millis,
}

/// An open table document, held in memory: its KDM state, the index derived from it
/// ([`crate::index::Index`]), and what the session keeps beside them ([`Session`]). No file on
/// disk is ever opened.
///
/// Every mutation is one transaction of the KDM state, applied to the index; reads go to the
/// index. See [`crate::kdm::commit`]. The file is [`TableFile::content_bytes`].
pub struct TableFile {
    pub(crate) kdm_state: KdmState,
    pub(crate) origin: Origin,
    pub(crate) base: Option<ObjectId>,
    /// The bases and links incremental repairs need, kept from write to write.
    pub(crate) repair_index: repair::RepairIndex,
    pub(crate) last_change: Option<TableChange>,
    pub(crate) ordered: bool,
    /// Why this handle refuses writes, when it does.
    pub(crate) read_only: Option<String>,
    /// The steps the last undo or redo passed over ([`TableFile::take_passed_steps`]).
    pub(crate) passed: usize,
    /// The earliest version the KDM state's change log reaches: the version it was loaded or
    /// adopted at (a KDM state holds the changes of its own session only).
    pub(crate) floor: Version,
    /// The KDM state version this handle's session started at (its open, or the KDM state it
    /// adopted): the session's record history holds what came after it, and
    /// [`TableFile::stored_record_history`] derives what came before it from the KDM state.
    pub(crate) session_start: Version,
    /// The entries of the file it was opened from that this build does not know (no package
    /// asset among them), written back by every save of the same document (M25).
    pub(crate) extra: Vec<(String, Vec<u8>)>,
    /// The document's in-memory index: every write is applied to it.
    pub(crate) index: Index,
    /// What the index reported for the last write ([`TableFile::take_index_change`]).
    pub(crate) index_change: Option<TableChange>,
    /// What the session holds beside the document: its record history, origin log and
    /// attachment bytes.
    pub(crate) session: Session,
    /// The session's document id: the KDM state's KDM id, or the id a new document was created
    /// with when that is no UUID.
    pub(crate) document_id: String,
    /// When the session's document was made and last changed, for a document whose base has no
    /// times of its own.
    pub(crate) created_at: Millis,
    pub(crate) updated_at: Millis,
}

impl std::fmt::Debug for TableFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableFile").field("doc_id", &self.kdm_state.doc_id()).finish()
    }
}

impl TableFile {
    /// Creates a new document, held in memory: [`TableFile::content_bytes`] answers its file.
    pub fn create_in_memory(options: &CreateOptions) -> Result<Self> {
        let (document_id, doc_id, spec) = initialize_document(options);
        let (created, updated) = (spec.created_at.unwrap_or_default(), spec.updated_at.unwrap_or_default());
        let (kdm_state, _) = KdmState::create_with(schema(), doc_id, crate::ids::actor(), &Origin::system("create"), |tx| {
            model::create_base(tx, &spec).map_err(|err| kition_kdm::KdmError::Engine(err.to_string()))
        })?;
        // The session starts from the document's state, under a new actor, as an open does.
        let kdm_state = KdmState::load(schema(), &kdm_state.snapshot()?, crate::ids::actor())?;
        Self::with_kdm_state(kdm_state, document_id, created, updated, None)
    }

    /// Creates a document whose KDM state is the document `changes` holds (a full export, or a
    /// snapshot, of another KDM state: [`KdmState::export_changes`] from [`Version::empty`]), under a
    /// new actor: the same KDM document, so the two exchange changes from then on. Its index is
    /// built from it, the document's own `documentId` is its KDM id, and nothing is an undo
    /// step. Refuses bytes that are no KDM export of a table document
    /// ([`TableFileError::Kdm`]).
    pub fn create_from_kdm_state_in_memory(changes: &[u8]) -> Result<Self> {
        let kdm_state = KdmState::load(schema(), changes, crate::ids::actor())?;
        Self::from_kdm_state(kdm_state, now_millis(), Vec::new())
    }

    /// Opens a `.ktable` file's bytes (what [`TableFile::content_bytes`] answers): the container
    /// is read ([`crate::container`]), its content loaded as a KDM state on a new line of changes
    /// (the document's id and its objects' ids kept), the attachments a package carries taken
    /// into the session, and the index built from the KDM state. Refuses,
    /// opening nothing, bytes that are no table file (`not-a-table`), a damaged file (`damaged`,
    /// also a `meta.json` naming another document than its content) and a newer one (`too-new`):
    /// [`TableFileError::Invalid`] with that code first.
    pub fn open_bytes(bytes: &[u8]) -> Result<Self> {
        let (parts, kdm_state) = read_file(bytes)?;
        let created =
            kition_time::source_date_epoch().map(|seconds| seconds.saturating_mul(1000)).or_else(|| base_time(&kdm_state)).unwrap_or_else(now_millis);
        let assets = crate::container::packed_assets(&parts.extra);
        let extra = parts.extra.into_iter().filter(|(name, _)| !crate::container::is_packed(name)).collect();
        let mut file = Self::from_kdm_state(kdm_state, created, extra)?;
        if !assets.is_empty() {
            file.take_packed_assets(&assets)?;
        }
        Ok(file)
    }

    /// A copy of this session held apart from it (its KDM state's state, index, record history,
    /// origin log and attachments as they are now, under a new actor and without undo history):
    /// what a write that may fail is undone to.
    pub fn session_copy(&self) -> Result<Self> {
        let kdm_state = KdmState::load(schema(), &self.kdm_state.snapshot()?, crate::ids::actor())?;
        let mut file = Self::with_kdm_state(kdm_state, self.document_id.clone(), self.created_at, self.updated_at, Some(self.index.clone()))?;
        file.session = self.session.clone();
        file.extra = self.extra.clone();
        file.read_only = self.read_only.clone();
        Ok(file)
    }

    /// A session of the document `kdm_state` holds: its `documentId` is the KDM state's KDM id, it
    /// was made at `now`, and `extra` are the file's other entries, written back by every save.
    fn from_kdm_state(kdm_state: KdmState, now: i64, extra: Vec<(String, Vec<u8>)>) -> Result<Self> {
        let document_id = kdm_state.doc_id().to_string();
        let mut file = Self::with_kdm_state(kdm_state, document_id, now, now, None)?;
        file.extra = extra;
        Ok(file)
    }

    /// A session of `kdm_state`, whose rows name `documentId`. `index` is the KDM state's index
    /// when the caller has it (else it is built).
    fn with_kdm_state(kdm_state: KdmState, document_id: String, created_at: Millis, updated_at: Millis, index: Option<Index>) -> Result<Self> {
        let index = match index {
            Some(index) => index,
            None => {
                // The rows name the session's document id, which may not be its KDM id.
                let mut index = Index::build(&kdm_state)?;
                index.set_document_id(document_id.clone());
                index
            }
        };
        let base = find_base(&index, &kdm_state);
        let session = Session::new(document_id.clone());
        Ok(Self {
            index,
            index_change: None,
            session,
            // Built by the first write that repairs: it reads every object.
            repair_index: RepairIndex::default(),
            floor: kdm_state.version(),
            session_start: kdm_state.version(),
            kdm_state,
            origin: Origin::system("unknown"),
            base,
            last_change: None,
            ordered: false,
            read_only: None,
            passed: 0,
            extra: Vec::new(),
            document_id,
            created_at,
            updated_at,
        })
    }

    /// The document's in-memory index.
    pub fn index(&self) -> &Index {
        &self.index
    }

    /// What the session holds beside the document: the record history of this session's
    /// writes, its origin log and the attachment bytes it holds.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// What applying the last write to the index reported, once.
    pub fn take_index_change(&mut self) -> Option<TableChange> {
        self.index_change.take()
    }

    /// Why this handle refuses writes; `None` when it accepts them.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The document's KDM state.
    pub fn kdm_state(&self) -> &KdmState {
        &self.kdm_state
    }

    /// The document's base object (the one its writes go to), when it has one. Read this rather
    /// than looking for the base among the KDM state's objects, which decodes every record of a
    /// document loaded from a snapshot.
    pub fn base_object(&self) -> Option<&ObjectId> {
        self.base.as_ref()
    }

    /// A read view of the KDM state that knows the document's base.
    pub(crate) fn model_view(&self) -> crate::kdm::read::ModelView<'_> {
        match &self.base {
            Some(base) => crate::kdm::read::ModelView::with_base(&self.kdm_state, base.clone()),
            None => crate::kdm::read::ModelView::new(&self.kdm_state),
        }
    }

    pub fn info(&self) -> Result<Info> {
        // The base's title (a document without a base has none).
        let title = match &self.base {
            Some(base) => self.kdm_state.get(base, "title")?.as_str().unwrap_or_default().to_owned(),
            None => String::new(),
        };
        // The base's times, which the file keeps; a base without them has the session's.
        let times = self.base.as_ref().and_then(|base| crate::kdm::times::of(&self.kdm_state, base).ok()).filter(|times| times.created_at != 0);
        Ok(Info {
            document_id: self.document_id.clone(),
            title,
            format: FORMAT.to_owned(),
            format_version: FORMAT_VERSION,
            schema_version: SCHEMA_VERSION,
            created_at: times.map_or(self.created_at, |times| times.created_at),
            updated_at: times.map_or(self.updated_at, |times| times.updated_at),
        })
    }
}

/// The container's parts of `bytes` and the KDM state its content loads as (a new actor), checked
/// against `meta.json` (M26: the document it names is the content's). A file holds content, never a
/// host's snapshot (data model 7.4, C10): one with a `version` is `damaged`, since read as a
/// snapshot it would keep another session's line of changes and list items naming no object
/// (C13). Every refusal is [`TableFileError::Invalid`], its message starting with the code:
/// `not-a-table`, `damaged` or `too-new`.
pub(crate) fn read_file(bytes: &[u8]) -> Result<(crate::container::Container, KdmState)> {
    let parts = crate::container::read(bytes).map_err(|error| TableFileError::invalid(error.to_string()))?;
    let kdm_state = KdmState::load(schema(), &parts.content, crate::ids::actor()).map_err(refused_content)?;
    if holds_version(&parts.content)? {
        return Err(TableFileError::invalid("damaged: content.json holds a `version`: it is a host's snapshot, not a file's content"));
    }
    let doc_id = kdm_state.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(TableFileError::invalid(format!("damaged: meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    Ok((parts, kdm_state))
}

/// Whether `content`, which loads, is a host's snapshot: its header has a `version`, wherever it
/// stands among the keys (C15). [`KdmState::load`] takes both and does not say which it read. Reads
/// past every other value without building it.
fn holds_version(content: &[u8]) -> Result<bool> {
    #[derive(serde::Deserialize)]
    struct Header {
        version: Option<serde::de::IgnoredAny>,
    }
    let header: Header = serde_json::from_slice(content)?;
    Ok(header.version.is_some())
}

/// Why a file's content does not load, by the file's codes: `too-new` for a newer schema,
/// `not-a-table` for another kit's schema, else `damaged`.
pub(crate) fn refused_content(error: kition_kdm::KdmError) -> TableFileError {
    match error {
        kition_kdm::KdmError::NewerSchema { .. } => TableFileError::invalid(format!("too-new: {error}")),
        kition_kdm::KdmError::Schema(_) => TableFileError::invalid(format!("not-a-table: {error}")),
        other => TableFileError::invalid(format!("damaged: {other}")),
    }
}

/// When the document was made: the time of its base object's id (a UUID v7, made with the
/// document). A file holds no time of its own (M25), so this is what a session opened from one
/// reads as its creation time, the same at every open; a
/// reproducible run (`SOURCE_DATE_EPOCH`) reads that time instead.
fn base_time(kdm_state: &KdmState) -> Option<Millis> {
    id_time(&kdm_state.objects_of_type(BASE).into_iter().next()?)
}

/// The time a UUID v7 object id (in the KDM's compact form) was made; `None` for any other id.
fn id_time(id: &ObjectId) -> Option<Millis> {
    let (seconds, nanos) = uuid::Uuid::from_u128(id.to_u128()?).get_timestamp()?.to_unix();
    i64::try_from(seconds.saturating_mul(1000).saturating_add(u64::from(nanos / 1_000_000))).ok()
}

/// The document's base: the one the index found while it is still a Base, else the first Base
/// object. Finding it by its type reads every object of the KDM state, which for a table loaded
/// from a snapshot means decoding every record: most of an open's time on a large table.
pub(crate) fn find_base(index: &crate::index::Index, kdm_state: &KdmState) -> Option<ObjectId> {
    if let Some(id) = index.base()
        && kdm_state.object_type(id).is_ok_and(|ty| ty == BASE)
    {
        return Some(id.clone());
    }
    kdm_state.objects_of_type(BASE).into_iter().next()
}

/// The session's document id, the KDM document id and the base a new document starts with. A
/// document id that is not a UUID stays the session's and the document gets a new KDM id.
fn initialize_document(options: &CreateOptions) -> (String, DocId, BaseSpec) {
    let created = options.created_at.unwrap_or_else(now_millis);
    let updated = options.updated_at.unwrap_or(created);
    let document_id = match options.document_id.trim() {
        "" => crate::ids::uuid().to_string(),
        id => id.to_owned(),
    };
    let title = options.title.trim().to_owned();
    let meta: Value = match options.meta_json.trim() {
        "" => Value::Null,
        // The document holds JSON: anything else is none.
        raw => serde_json::from_str(raw).unwrap_or(Value::Null),
    };
    let doc_id = DocId::parse(&document_id).unwrap_or_default();
    (
        document_id,
        doc_id,
        BaseSpec {
            title,
            description: options.description.clone(),
            icon: options.icon.clone(),
            color: options.color.clone(),
            meta,
            created_at: Some(created),
            updated_at: Some(updated),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_an_object_id_in_the_compact_form() {
        let millis: Millis = 1_794_182_400_123;
        let made = uuid::Builder::from_unix_timestamp_millis(u64::try_from(millis).unwrap_or_default(), &[0; 10]).into_uuid();
        assert_eq!(id_time(&ObjectId::from_u128(made.as_u128())), Some(millis));
        assert_eq!(id_time(&crate::ids::object()).map(|time| time > 0), Some(true));
        assert_eq!(id_time(&ObjectId::from_string("page:1")), None);
    }
}
