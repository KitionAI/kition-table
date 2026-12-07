//! Creating and opening table documents: a session held in memory (the KDM replica and the
//! relational projection in an in-memory SQLite database), read from and saved to a `.ktable`
//! file's bytes ([`crate::container`]).

use std::collections::BTreeMap;

use kition_kdm::{DocId, ObjectId, Origin, Replica, Version};
use kition_time::{Millis, now_millis};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::kdm::model::BASE;
use crate::kdm::model::{self, BaseSpec};
use crate::kdm::project::{self, TableChange};
use crate::kdm::repair::RepairIndex;
use crate::kdm::{repair, schema, store};
use crate::schema::{INDEXES, TABLES};
use crate::{Result, TableFileError};

/// The file's format: `meta.json`'s `format` ([`crate::container::FORMAT`]).
pub const FORMAT: &str = crate::container::FORMAT;
/// The container version this build writes ([`crate::container::FORMAT_VERSION`]).
pub const FORMAT_VERSION: i64 = crate::container::FORMAT_VERSION as i64;
/// The session's own schema: it holds its table document's KDM replica, and the relational
/// tables are its projection; every timestamp is INTEGER Unix milliseconds.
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

/// An open table document: its KDM replica and one in-memory SQLite connection holding the
/// replica's store and its relational projection (a session; no file on disk is ever opened).
///
/// Every mutation is one transaction of the replica, stored (`kdm::store`) and projected onto
/// the relational tables (`kdm::project`) in one SQL transaction; reads go to the relational
/// tables. See [`crate::kdm::commit`]. The file is [`TableFile::content_bytes`].
pub struct TableFile {
    pub(crate) conn: Connection,
    pub(crate) replica: Replica,
    pub(crate) origin: Origin,
    /// The stored replica's version: the `since` of the next append.
    pub(crate) since: Version,
    /// The store's head as this handle last read or wrote it. [`TableFile::compact_log`] moves it
    /// through a shared handle.
    pub(crate) head: std::cell::RefCell<store::Head>,
    pub(crate) base: Option<ObjectId>,
    /// The bases and links incremental repairs need, kept from write to write.
    pub(crate) repair_index: repair::RepairIndex,
    pub(crate) last_change: Option<TableChange>,
    pub(crate) ordered: bool,
    /// A failed write could not reload the replica; the next write reloads it first.
    pub(crate) stale: bool,
    /// Why this handle refuses writes, when it does.
    pub(crate) read_only: Option<String>,
    /// The steps the last undo or redo passed over ([`TableFile::take_passed_steps`]).
    pub(crate) passed: usize,
    /// The earliest version the replica's change log reaches: the version it was loaded or
    /// adopted at (a replica holds the changes of its own session only).
    pub(crate) floor: Version,
    /// The replica version this handle's session started at (its open, or the stored replica it
    /// adopted): the record history rows (`kition_record_history`) hold what came after it, and
    /// [`TableFile::stored_record_history`] derives what came before it from the replica.
    pub(crate) session_start: Version,
    /// The entries of the file it was opened from that this build does not know (no package
    /// asset among them), written back by every save of the same document (M25).
    pub(crate) extra: Vec<(String, Vec<u8>)>,
    /// The document's in-memory index, kept beside the relational projection: every write is
    /// applied to both (plan 2026-12-06-table-no-sqlite, stage 6).
    pub(crate) index: crate::index::Index,
    /// What the index reported for the last write ([`TableFile::take_index_change`]).
    pub(crate) index_change: Option<TableChange>,
    /// What the session holds beside the document: its record history (stage 6b).
    pub(crate) session: crate::session::Session,
}

impl std::fmt::Debug for TableFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableFile").field("doc_id", &self.replica.doc_id()).finish()
    }
}

impl TableFile {
    /// Creates a new document, held in memory: [`TableFile::content_bytes`] answers its file.
    pub fn create_in_memory(options: &CreateOptions) -> Result<Self> {
        let mut conn = session_database()?;
        create_schema(&mut conn)?;
        let (doc_id, spec) = initialize_document(&mut conn, options)?;
        let (replica, _) = Replica::create_with(schema(), doc_id, crate::ids::actor(), &Origin::system("create"), |tx| {
            model::create_base(tx, &spec).map_err(|err| kition_kdm::KdmError::Engine(err.to_string()))
        })?;
        {
            let tx = conn.transaction()?;
            let now = now_millis();
            store::save_initial(&tx, &replica, now)?;
            project::rebuild(&tx, &replica, now)?;
            let position = store::stored_position(&tx)?;
            store::set_projected_position(&tx, position)?;
            tx.commit()?;
        }
        Self::attach(conn, None)
    }

    /// Creates a document whose replica is the document `changes` holds (a full export, or a
    /// snapshot, of another replica: [`Replica::export_changes`] from [`Version::empty`]), under a
    /// new actor: the same KDM document, so the two exchange changes from then on. The relational
    /// tables are projected from it, the document's own `document_id` is its KDM id, and nothing
    /// is an undo step. Refuses bytes that are no KDM export of a table document
    /// ([`TableFileError::Kdm`]).
    pub fn create_from_replica_in_memory(changes: &[u8]) -> Result<Self> {
        let replica = Replica::load(schema(), changes, crate::ids::actor())?;
        Self::from_replica(replica, now_millis(), Vec::new())
    }

    /// Opens a `.ktable` file's bytes (what [`TableFile::content_bytes`] answers): the container
    /// is read ([`crate::container`]), its content loaded as a replica on a new line of changes
    /// (the document's id and its objects' ids kept), the attachments a package carries taken
    /// into the session, and the relational projection built from the replica in memory. Refuses,
    /// opening nothing, bytes that are no table file (`not-a-table`), a damaged file (`damaged`,
    /// also a `meta.json` naming another document than its content) and a newer one (`too-new`):
    /// [`TableFileError::Invalid`] with that code first.
    pub fn open_bytes(bytes: &[u8]) -> Result<Self> {
        let (parts, replica) = read_file(bytes)?;
        let created =
            kition_time::source_date_epoch().map(|seconds| seconds.saturating_mul(1000)).or_else(|| base_time(&replica)).unwrap_or_else(now_millis);
        let assets = crate::container::packed_assets(&parts.extra);
        let extra = parts.extra.into_iter().filter(|(name, _)| !crate::container::is_packed(name)).collect();
        let file = Self::from_replica(replica, created, extra)?;
        if !assets.is_empty() {
            file.take_packed_assets(&assets)?;
        }
        Ok(file)
    }

    /// A copy of this session held apart from it (its replica's store, projection, record history
    /// and attachments as they are now): what a write that may fail is undone to.
    pub fn session_copy(&self) -> Result<Self> {
        let mut conn = session_database()?;
        {
            let copy = rusqlite::backup::Backup::new(&self.conn, &mut conn)?;
            if copy.step(-1)? != rusqlite::backup::StepResult::Done {
                return Err(TableFileError::invalid("the session could not be copied"));
            }
        }
        let mut file = Self::attach(conn, Some(self.index.clone()))?;
        file.session = self.session.clone();
        file.extra = self.extra.clone();
        file.read_only = self.read_only.clone();
        Ok(file)
    }

    /// Writes the document `replica` holds into a new session: its `document_id` is the
    /// replica's KDM id, the tables are projected from it at `now`, and `extra` are the file's
    /// other entries, written back by every save.
    fn from_replica(replica: Replica, now: i64, extra: Vec<(String, Vec<u8>)>) -> Result<Self> {
        let mut conn = session_database()?;
        create_schema(&mut conn)?;
        {
            let tx = conn.transaction()?;
            set_meta(&tx, "document_id", &replica.doc_id().to_string())?;
            set_meta(&tx, "created_at", &now.to_string())?;
            set_meta(&tx, "updated_at", &now.to_string())?;
            store::save_initial(&tx, &replica, now)?;
            project::rebuild(&tx, &replica, now)?;
            let position = store::stored_position(&tx)?;
            store::set_projected_position(&tx, position)?;
            tx.commit()?;
        }
        let head = store::head(&conn)?;
        let mut file = Self::with_replica(conn, head, replica, None)?;
        file.extra = extra;
        Ok(file)
    }

    /// Loads the stored replica and the store's head together (one read transaction).
    /// `index` is the replica's index when the caller has it (else it is built).
    fn attach(conn: Connection, index: Option<crate::index::Index>) -> Result<Self> {
        let (head, replica) = load_consistent(&conn)?;
        Self::with_replica(conn, head, replica, index)
    }

    /// A handle on the session database `conn`, whose store holds `replica` at `head`.
    fn with_replica(conn: Connection, head: store::Head, replica: Replica, index: Option<crate::index::Index>) -> Result<Self> {
        let document_id = get_meta(&conn, "document_id")?.unwrap_or_default();
        let index = match index {
            Some(index) => index,
            None => {
                // The rows name the session's document id, which may not be its KDM id.
                let mut index = crate::index::Index::build(&replica)?;
                index.set_document_id(document_id.clone());
                index
            }
        };
        let base = find_base(&index, &replica);
        let session = crate::session::Session::new(document_id);
        Ok(Self {
            index,
            index_change: None,
            session,
            since: replica.version(),
            // Built by the first write that repairs: it reads every object.
            repair_index: RepairIndex::default(),
            floor: replica.version(),
            session_start: replica.version(),
            conn,
            replica,
            origin: Origin::system("unknown"),
            head: std::cell::RefCell::new(head),
            base,
            last_change: None,
            ordered: false,
            stale: false,
            read_only: None,
            passed: 0,
            extra: Vec::new(),
        })
    }

    /// The document's in-memory index, kept beside the relational projection.
    pub fn index(&self) -> &crate::index::Index {
        &self.index
    }

    /// What the session holds beside the document: the record history of this session's
    /// writes, fed beside the relational one (`record.history` still reads that).
    pub fn session(&self) -> &crate::session::Session {
        &self.session
    }

    /// What applying the last write to the index reported (the relational projection's report
    /// is what the write answered), once.
    pub fn take_index_change(&mut self) -> Option<TableChange> {
        self.index_change.take()
    }

    /// Why this handle refuses writes; `None` when it accepts them.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// The document's KDM replica.
    pub fn replica(&self) -> &Replica {
        &self.replica
    }

    /// The document's base object (the one its writes go to), when it has one. Read this rather
    /// than looking for the base among the replica's objects, which decodes every record of a
    /// document loaded from a snapshot.
    pub fn base_object(&self) -> Option<&ObjectId> {
        self.base.as_ref()
    }

    /// A read view of the replica that knows the document's base.
    pub(crate) fn model_view(&self) -> crate::kdm::read::ModelView<'_> {
        match &self.base {
            Some(base) => crate::kdm::read::ModelView::with_base(&self.replica, base.clone()),
            None => crate::kdm::read::ModelView::new(&self.replica),
        }
    }

    pub fn info(&self) -> Result<Info> {
        let meta = self.meta()?;
        let get = |key: &str| meta.get(key).cloned().unwrap_or_default();
        let document_id = get("document_id");
        // The base's title (a document without a base has none).
        let title = match &self.base {
            Some(base) => self.replica.get(base, "title")?.as_str().unwrap_or_default().to_owned(),
            None => String::new(),
        };
        // The base's times, which the file keeps; a base without them has the session's.
        let times = self.base.as_ref().and_then(|base| crate::kdm::times::of(&self.replica, base).ok()).filter(|times| times.created_at != 0);
        Ok(Info {
            document_id,
            title,
            format: get("format"),
            format_version: atoi(&get("format_version")),
            schema_version: atoi(&get("schema_version")),
            created_at: times.map_or_else(|| atoi(&get("created_at")), |times| times.created_at),
            updated_at: times.map_or_else(|| atoi(&get("updated_at")), |times| times.updated_at),
        })
    }

    pub fn meta(&self) -> Result<BTreeMap<String, String>> {
        let mut statement = self.conn.prepare("SELECT key, value FROM kition_meta")?;
        let rows = statement
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
            .collect::<std::result::Result<BTreeMap<_, _>, _>>()?;
        Ok(rows)
    }

    pub fn get_meta(&self, key: &str) -> Result<String> {
        Ok(self.conn.query_row("SELECT value FROM kition_meta WHERE key = ?1", [key], |row| row.get(0))?)
    }

    /// Writes one key of the session's own bookkeeping (`kition_meta`: format, versions, ...).
    /// This is not part of the table document, so it is no KDM transaction, and no file holds it.
    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.writable()?;
        set_meta(&self.conn, key, value)
    }
}

/// The container's parts of `bytes` and the replica its content loads as (a new actor), checked
/// against `meta.json` (M26: the document it names is the content's). Every refusal is
/// [`TableFileError::Invalid`], its message starting with the code: `not-a-table`, `damaged` or
/// `too-new`.
pub(crate) fn read_file(bytes: &[u8]) -> Result<(crate::container::Container, Replica)> {
    let parts = crate::container::read(bytes).map_err(|error| TableFileError::invalid(error.to_string()))?;
    let replica = Replica::load(schema(), &parts.content, crate::ids::actor()).map_err(refused_content)?;
    let doc_id = replica.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(TableFileError::invalid(format!("damaged: meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    Ok((parts, replica))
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
/// reads as its creation time (and the projection's times), the same at every open; a
/// reproducible run (`SOURCE_DATE_EPOCH`) reads that time instead.
fn base_time(replica: &Replica) -> Option<Millis> {
    let base = replica.objects_of_type(BASE).into_iter().next()?;
    let (seconds, nanos) = uuid::Uuid::parse_str(base.as_str()).ok()?.get_timestamp()?.to_unix();
    i64::try_from(seconds.saturating_mul(1000).saturating_add(u64::from(nanos / 1_000_000))).ok()
}

/// The document's base: the one the index found while it is still a Base, else the first Base
/// object. Finding it by its type reads every object of the replica, which for a table loaded
/// from a snapshot means decoding every record: most of an open's time on a large table.
pub(crate) fn find_base(index: &crate::index::Index, replica: &Replica) -> Option<ObjectId> {
    if let Some(id) = index.base()
        && replica.object_type(id).is_ok_and(|ty| ty == BASE)
    {
        return Some(id.clone());
    }
    replica.objects_of_type(BASE).into_iter().next()
}

/// A new session database: SQLite in memory, never a file on disk.
fn session_database() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

/// The store's head and its replica, read in one transaction so they agree.
pub(crate) fn load_consistent(conn: &Connection) -> Result<(store::Head, Replica)> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Deferred)?;
    let head = store::head(&tx)?;
    let replica = load_replica(&tx)?;
    tx.commit()?;
    Ok((head, replica))
}

/// Loads the stored replica with a new random actor.
pub(crate) fn load_replica(conn: &Connection) -> Result<Replica> {
    store::load(conn, schema(), crate::ids::actor())?.ok_or_else(|| TableFileError::Kdm("the session holds no kdm replica".into()))
}

/// Gives a new file every table (KDM tables included) at the current version.
pub(crate) fn create_schema(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    for (_, create, _) in TABLES {
        tx.execute_batch(&create.replacen("CREATE TABLE ", "CREATE TABLE IF NOT EXISTS ", 1))?;
    }
    for index in INDEXES {
        tx.execute_batch(index)?;
    }
    store::ensure_tables(&tx)?;
    set_meta(&tx, "format", FORMAT)?;
    set_meta(&tx, "format_version", &FORMAT_VERSION.to_string())?;
    set_meta(&tx, "schema_version", &SCHEMA_VERSION.to_string())?;
    tx.commit()?;
    Ok(())
}

/// Writes the document row and its bookkeeping; answers the KDM document id and the base the
/// replica starts with. A document id that is not a UUID keeps its string in `kition_meta` and
/// gets a new KDM document id.
fn initialize_document(conn: &mut Connection, options: &CreateOptions) -> Result<(DocId, BaseSpec)> {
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
    let meta_json = if meta.is_null() { "{}".to_owned() } else { meta.to_string() };
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO kition_documents (id, title, description, icon, color, meta_json, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![document_id, title, options.description.trim(), options.icon.trim(), options.color.trim(), meta_json, created, updated],
    )?;
    set_meta(&tx, "document_id", &document_id)?;
    set_meta(&tx, "created_at", &created.to_string())?;
    set_meta(&tx, "updated_at", &updated.to_string())?;
    set_meta(&tx, "schema_version", &SCHEMA_VERSION.to_string())?;
    tx.commit()?;
    let doc_id = DocId::parse(&document_id).unwrap_or_default();
    Ok((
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
    ))
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT INTO kition_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])?;
    Ok(())
}

/// `None` when `key` is not set. Shared with `crate::kdm::store`, which also keys its bookkeeping
/// off `kition_meta`.
pub(crate) fn get_meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM kition_meta WHERE key = ?1", [key], |row| row.get(0)).optional()?)
}

pub(crate) fn column_names(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(names)
}

pub(crate) fn atoi(value: &str) -> i64 {
    let trimmed = value.trim();
    let end = trimmed.char_indices().find(|(i, c)| !(c.is_ascii_digit() || (*i == 0 && (*c == '-' || *c == '+')))).map_or(trimmed.len(), |(i, _)| i);
    trimmed[..end].parse().unwrap_or(0)
}
