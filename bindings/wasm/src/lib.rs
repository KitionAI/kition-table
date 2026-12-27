//! # kition-table-kit
//!
//! The Table engine for Kition's in-page editor: a Kition table document (`.ktable`, the Kition
//! document file holding its KDM content) opened in memory, edited, and saved, from JavaScript
//! (WebAssembly) on the Kition SDK.
//!
//! The engine is Kition's own: `kition-table-file` (the file and the document's session, with
//! its in-memory index) and `kition-table-api` (the data-document requests, answered with exactly
//! the JSON Kition's runtime routes answer). [`TableDocument`] implements `KitDocument` (contract 1) over
//! them:
//!
//! - `call(method, params)` (an extra reached with `KitEngine.invoke('call', …)`) and the
//!   commands of the same ids run one `kition-table-api` request and answer
//!   `{ "result", "change" }`: the route's answer and the `TableChange` the request made (null
//!   when it changed nothing), in the shape `table/changed` carries.
//! - `file.get` answers the one document, as the runtime's `GET /data-documents/{id}`
//!   does, with its tables and dashboard summaries.
//! - `edit.undo` and `edit.redo` are `history.undo` and `history.redo`.
//! - The KDM state members (`version`, `exportChanges`, `importChanges`, `docId`, `hasKdmState`) are
//!   the file's own KDM state, so the document keeps its KDM identity across saves without the
//!   host keeping a KDM state. Imported changes queue their `TableChange` for `takeImported`.
//! - `render` is the document's picture (what the editor shows), and `file.render` (the
//!   manifest's `agent.render`) the same of a diagnostic's target, a table, a view or a range of
//!   its rows as PNG at a scale and size budget (KHP A39); the editor never draws with them.
//! - `save` answers the document's content, not its history (kition-sdk data model 7.3 and 7.4;
//!   `kition_table_file`'s `content`): the file holds the KDM state's content (`content.json`), and a
//!   package also the bytes of the blobs it names (`assets/<sha256>`). The session keeps its
//!   change log; the host stores the KDM state's snapshot and its checkpoints.
//! - Attachments are blobs the session holds (`kition_table_file::blobs`): `attachment.add`
//!   stores a file's bytes and answers the attachment value naming them, `attachment.get` answers
//!   a blob's bytes, and a save carries them in the package, so an embedding application shows
//!   and adds pictures with nothing but the file.
//!   The KDM state's blob members (`blobs`, `blobsSince`, `addBlobs`) carry them to co-editors
//!   beside the changes that name them.

use std::cell::RefCell;
use std::sync::Arc;

use base64::Engine as _;
pub use kition_kdm::Origin;
use kition_kdm::{OriginKind, UndoScope, Version};
use kition_kit::KitCommand;
/// The document contract used by this SDK, for native hosts without a separate SDK pin.
pub use kition_kit::KitDocument;
use kition_table_api::respond::{change_json, dashboards_of, tables_of};
use kition_table_api::tables::{add_table, blank_table_seed, default_table_seed};
use kition_table_api::{DocRef, METHODS};
use kition_table_file::{CreateOptions, TableChange, TableFile};
use serde_json::{Value, json};

pub mod acts;
mod address;
pub mod agent;
mod agent_gate;
pub mod agent_ids;
pub mod agent_read;
pub mod agent_write;
mod bands;
mod check;
mod collaboration;
pub mod comments;
pub mod common;
mod context;
mod dependencies;
pub mod export;
mod files;
mod grid;
mod grid_edit;
mod guard_ids;
pub mod inspect;
mod model;
pub mod outline;
mod params;
mod place;
mod preview;
pub mod query_words;
#[cfg(target_arch = "wasm32")]
mod web;

pub use context::EDITOR_STATE;

/// The `kit.table` KDM schema (`model/schema.json`): the schema of the KDM state every `.ktable`
/// file holds, as Kition's `kition-table-file` embeds it, for the object model and its typings.
pub const MODEL_SCHEMA: &str = include_str!("../../../model/schema.json");

/// The document id requests and answers name: an embedded document is the only one there is.
pub const DOCUMENT_ID: i64 = 1;

/// The methods beyond `kition-table-api`'s [`METHODS`] that [`TableDocument::call`] answers.
pub const DOCUMENT_METHODS: &[(&str, &str)] = &[("file.get", "GET /data-documents/{documentId}")];

/// The engine's own methods (`docs/features/engine-commands.md`): file import (`kition-table-import`), AI
/// fields without the model call (`kition-table-ai`), and the records changed since a version.
/// Each names the runtime route it replaces, or `-` when it replaces none.
pub const ENGINE_METHODS: &[(&str, &str)] = &[
    ("file.previewImport", "POST /data-imports/preview"),
    ("file.runImport", "POST /data-imports"),
    ("ai.prepare", "POST /tables/{tableId}/fields/{fieldId}/ai/run"),
    ("ai.apply", "POST /tables/{tableId}/fields/{fieldId}/ai/run"),
    ("change.list", "-"),
    ("file.read", "-"),
    ("preview.show", "-"),
];

/// What the commands of [`ENGINE_METHODS`] take, for `commands()`. No word that names a file or
/// folder (see [`command`]).
const ENGINE_PARAMS: &[(&str, &str)] = &[
    ("file.previewImport", "{fileName, content (base64 of the bytes), source?, sheet?}: the data-import preview request"),
    (
        "file.runImport",
        "the data-import execute request (its destination table, writeMode, schemaMode, uniqueBy?, fieldOverrides?, importToken?) with fileName, content (base64 of the bytes), and sheet?",
    ),
    ("ai.prepare", "{tableId, fieldId, recordId? | recordIds?, limit?, action?, config?}: the prompts of an AI field run, for the host to generate"),
    (
        "ai.apply",
        "{tableId, fieldId, recordId?, action?, config?, results: [{recordId, text? | image? | images? | error?}]}: what the host generated",
    ),
    (
        "change.list",
        "{version (base64 of a version; empty for every change)}: the records created, updated, and deleted since it, with their origins",
    ),
    (
        "file.read",
        "{tableId | viewId, limit?, cursor?}: the records of one table, or of one view (filtered and in its order), under their field names, a page at a time; an answer's next is the step for the rest",
    ),
    ("preview.show", "{tableId?, viewId?, dashboardId?}: the table, view or dashboard the document's picture shows; {} shows what the editor opens"),
];

/// The param that runs a mutating command as a `system` origin (a host feature's write, outside
/// the person's undo): `"system:<name>"`.
pub const AS_ORIGIN_PARAM: &str = "asOrigin";

/// The methods that only read: their commands do not mutate, so a read-only session runs them.
pub const READ_METHODS: &[&str] = &[
    "file.get",
    "table.list",
    "field.list",
    "field.linkCandidates",
    "tableView.list",
    "tableView.getFilterTree",
    "tableView.getSorts",
    "tableView.getGroups",
    "tableView.listFields",
    "record.list",
    "record.history",
    "recordLink.list",
    "history.state",
    "dashboard.list",
    "attachment.get",
    "file.previewImport",
    "ai.prepare",
    "change.list",
    "file.read",
    "preview.show",
];

/// Where a document is in its edit history, so that undoing back to the saved state makes it
/// saved again. Every state the edits reach is a step: an edit makes a new one and keeps the one
/// it left for undo; undo and redo go back to the steps they left. Each request is one undo step
/// of the KDM state (see [`TableDocument::call`]), so these steps follow the KDM state's undo stack.
/// A change undo does not revert (another KDM state's, or a `system` write) leaves the history:
/// no step before it holds the document any more, so none of them is saved. The agent's steps are
/// not the person's history's either: whether an undo or a redo came back to what the file holds
/// past one of them is read from the document ([`TableDocument::stepped`]).
#[derive(Debug, Clone, Default)]
struct History {
    step: u64,
    last: u64,
    undo: Vec<u64>,
    redo: Vec<u64>,
    /// The step the file holds, or `None` when no step holds what the file holds.
    saved: Option<u64>,
}

impl History {
    fn fresh(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// An edit: a new step, after the one it left, which undo goes back to.
    fn edited(&mut self) {
        self.undo.push(self.step);
        self.redo.clear();
        self.step = self.fresh();
    }

    /// A change undo does not revert.
    fn left(&mut self) {
        self.step = self.fresh();
        self.saved = None;
    }

    /// Drops `count` steps of the undo list (`undo`) or the redo list that the KDM state passed
    /// over (their objects gone since), so the two lists stay in step.
    fn pass(&mut self, undo: bool, count: usize) {
        for _ in 0..count {
            if undo {
                self.undo.pop()
            } else {
                self.redo.pop()
            };
        }
    }

    fn undone(&mut self) {
        self.redo.push(self.step);
        self.step = self.undo.pop().unwrap_or_else(|| self.fresh());
    }

    fn redone(&mut self) {
        self.undo.push(self.step);
        self.step = self.redo.pop().unwrap_or_else(|| self.fresh());
    }

    fn unsaved(&self) -> bool {
        self.saved != Some(self.step)
    }
}

/// One open table document.
pub struct TableDocument {
    file: TableFile,
    doc: DocRef,
    name: String,
    revision: u64,
    /// Where the document is in its edit history ([`History`]), and so whether it is unsaved.
    history: History,
    /// The version of the KDM state whose content the file holds; `None` when it holds none of them.
    saved_version: Option<Version>,
    /// The history step and the version the last `save` wrote, until `mark_saved` records them
    /// (`save` takes `&self`).
    save_pending: RefCell<Option<(u64, Version)>>,
    /// `TableChange`s of imported KDM state changes, as `table/changed` carries them, until taken.
    imported: Vec<Value>,
    /// What the document's picture shows (`preview.show`); not saved.
    shown: kition_table_picture::Shown,
    /// The picture of the last revision and `shown` drawn.
    picture: RefCell<Option<(u64, kition_table_picture::Shown, Arc<kition_table_picture::Picture>)>>,
    /// The picture's size at the last revision and `shown` asked for, had without drawing it.
    size: RefCell<Option<Measured>>,
    /// The editor's arrangement of the view it shows (`gridOpen`, `gridSync`); not saved.
    grid: grid::Grid,
    /// The editor's grid in bands (`gridAxes`, `gridBands`); not saved.
    bands: bands::Bands,
    /// The object model's scratch KDM state (`modelDescribe`, `modelBatch`; [`model`]); not saved.
    exchange: kition_kit::session::model::Exchange,
    /// What the person the editor serves may do with comments (`setCommentRole`, KitCommon
    /// CM-C12): every comment command runs with it.
    comment_role: kition_kit::comments::Role,
    /// The display name of the person the editor serves (`setCommentName`, KitCommon CM-C12): a
    /// comment whose author is only a name is theirs when it is this name.
    comment_name: Option<String>,
}

/// A picture's size, and the revision and `shown` it was measured at.
struct Measured {
    revision: u64,
    shown: kition_table_picture::Shown,
    size: (u32, u32),
}

fn error(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// A request's error as `execute` answers it: wrong parameters the engine found (a record
/// `values` key that names no field) as a [`kition_kit::schema::refusal`], which the host answers
/// as `invalid_params` with `data.errors`; any other as its message.
fn api_error(err: kition_table_api::ApiError) -> String {
    match err {
        kition_table_api::ApiError::InvalidParams(issues) => kition_kit::schema::refusal(
            &issues
                .into_iter()
                .map(|issue| kition_kit::schema::ParamError { path: issue.path, message: issue.message, expected: issue.expected })
                .collect::<Vec<_>>(),
        ),
        other => other.to_string(),
    }
}

/// Every method [`TableDocument::call`] answers, with the runtime route it mirrors.
fn all_methods() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    DOCUMENT_METHODS.iter().chain(METHODS).chain(ENGINE_METHODS)
}

/// Whether `method` is one [`TableDocument::call`] answers.
pub fn known_method(method: &str) -> bool {
    all_methods().any(|(name, _)| *name == method)
}

/// Every method [`TableDocument::call`] answers, with the runtime route it mirrors (`-` for
/// none), as a JSON array of `[method, route]`.
pub fn methods_json() -> String {
    let all: Vec<[&str; 2]> = all_methods().map(|(method, route)| [*method, *route]).collect();
    serde_json::to_string(&all).unwrap_or_else(|_| "[]".to_owned())
}

/// Takes [`AS_ORIGIN_PARAM`] out of `params`: `None` when absent, the `system` origin it names,
/// or an error for anything else.
fn take_as_origin(params: &mut Value) -> Result<Option<Origin>, String> {
    let Some(value) = params.as_object_mut().and_then(|map| map.remove(AS_ORIGIN_PARAM)) else {
        return Ok(None);
    };
    let refused = || format!("{AS_ORIGIN_PARAM} must be a system origin: \"system:<name>\"");
    let name = value.as_str().and_then(|text| text.strip_prefix("system:")).ok_or_else(refused)?;
    let valid = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid {
        return Err(refused());
    }
    Ok(Some(Origin::system(name)))
}

/// The origin a method writes as when the caller names none and it is not the caller's own: the AI
/// field writes', as Kition's runtime wrote them.
fn method_origin(method: &str) -> Option<Origin> {
    (method == "ai.apply").then(kition_table_ai::apply_origin)
}

/// The scope an `undo` or `redo` request works in: its `scope` (`person` or `agent`), else `own`.
fn undo_scope(params: &Value, own: UndoScope) -> UndoScope {
    params["scope"].as_str().and_then(UndoScope::parse).unwrap_or(own)
}

/// A KDM version from base64 (`""`: the empty version).
fn decode_version(text: &str) -> Result<Version, String> {
    if text.trim().is_empty() {
        return Ok(Version::empty());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| "version must be base64".to_owned())?;
    Version::decode(&bytes).map_err(error)
}

/// Whether the KDM state's undo reverts writes of `origin`: `system` and `import` writes are not
/// undo steps.
fn undoable(origin: &Origin) -> bool {
    !matches!(origin.kind, OriginKind::System | OriginKind::Import)
}

/// The person of a session that names none, as a record's `createdBy` and a change's origin have them.
const SESSION_PERSON: &str = "kit";
/// The same person on a comment, as in every kit.
const COMMENT_PERSON: &str = "person:local";

/// The origin imported changes carry (`import:sync`), as the runtime's KDM state routes name it.
fn import_origin() -> Origin {
    Origin::new(OriginKind::Import, kition_table_file::kdm::commit::IMPORT_PRINCIPAL)
}

impl TableDocument {
    /// Undo (or Redo) is offered while either scope has a step (KitModel M12a).
    fn can_step(&self, undo: bool) -> bool {
        [UndoScope::Person, UndoScope::Agent].into_iter().any(|scope| self.file.can_step_in(scope, undo))
    }
}

impl TableDocument {
    fn from_file(mut file: TableFile, name: &str) -> Self {
        // A person's edits are undo steps; `import:sync` changes from co-editors never are.
        file.set_origin(Origin::person(SESSION_PERSON));
        let saved_version = Some(file.kdm_state_version());
        Self {
            file,
            doc: DocRef { document_id: DOCUMENT_ID, user_id: 0 },
            name: name.to_owned(),
            revision: 0,
            history: History { saved: Some(0), ..History::default() },
            saved_version,
            save_pending: RefCell::new(None),
            imported: Vec::new(),
            shown: kition_table_picture::Shown::default(),
            picture: RefCell::new(None),
            size: RefCell::new(None),
            grid: grid::Grid::default(),
            bands: bands::Bands::default(),
            exchange: kition_kit::session::model::Exchange::default(),
            comment_role: kition_kit::comments::Role::Edit,
            comment_name: None,
        }
    }

    /// The document's picture: what the editor shows of it, or what `preview.show` picked
    /// ([`kition_table_picture`]); drawn once per revision.
    fn picture(&self) -> Result<Arc<kition_table_picture::Picture>, String> {
        if let Some((revision, shown, picture)) = self.picture.borrow().as_ref()
            && *revision == self.revision
            && *shown == self.shown
        {
            return Ok(picture.clone());
        }
        // A table or view the picture showed may be gone: show what the editor opens then.
        let picture = kition_table_picture::draw(&self.file, &self.shown, None)
            .or_else(|_| kition_table_picture::draw(&self.file, &kition_table_picture::Shown::default(), None))
            .map(Arc::new)?;
        *self.picture.borrow_mut() = Some((self.revision, self.shown.clone(), picture.clone()));
        Ok(picture)
    }

    /// The picture's width and height ([`KitDocument::width`] and [`KitDocument::height`]): a
    /// host asks for them on opening and after every change, so they are measured
    /// ([`kition_table_picture::size`]) rather than drawn, unless the picture is drawn already.
    fn size(&self) -> (u32, u32) {
        if let Some((revision, shown, picture)) = self.picture.borrow().as_ref()
            && *revision == self.revision
            && *shown == self.shown
        {
            return (picture.width(), picture.height());
        }
        if let Some(measured) = self.size.borrow().as_ref()
            && measured.revision == self.revision
            && measured.shown == self.shown
        {
            return measured.size;
        }
        // As `picture` does: a table or view the picture showed may be gone.
        let size = kition_table_picture::size(&self.file, &self.shown)
            .or_else(|_| kition_table_picture::size(&self.file, &kition_table_picture::Shown::default()))
            .unwrap_or((1, 1));
        *self.size.borrow_mut() = Some(Measured { revision: self.revision, shown: self.shown.clone(), size });
        size
    }

    /// The open file, for reads the requests do not cover.
    pub fn file(&self) -> &TableFile {
        &self.file
    }

    /// Runs one request by method name (`kition-table-api`'s [`METHODS`], `file.get`, and
    /// [`ENGINE_METHODS`]) and answers `{ "result", "change" }`. A request that changed the
    /// document moves the revision and makes the document unsaved; undo back to the saved state
    /// makes it saved. A request is one undo step, however many writes it takes (an import too),
    /// unless it writes as an origin undo does not revert: `ai.apply` writes as
    /// `system:aifield` (as Kition's runtime did), and a request with
    /// `asOrigin: "system:<name>"` as that `system` origin (a host feature's write).
    ///
    /// An `file.runImport` that fails leaves the document as it was, with every step that could be
    /// undone and redone.
    pub fn call(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        let mut params = params.clone();
        let as_origin = take_as_origin(&mut params)?;
        if as_origin.is_some() && matches!(method, "history.undo" | "history.redo") {
            return Err(format!("{AS_ORIGIN_PARAM} cannot undo or redo"));
        }
        let Some(origin) = as_origin.or_else(|| method_origin(method)) else {
            return self.run(method, &params);
        };
        let previous = self.file.origin().clone();
        self.file.set_origin(origin);
        let answer = self.run(method, &params);
        self.file.set_origin(previous);
        answer
    }

    /// One request by method name, without the bookkeeping of [`TableDocument::run`]: its answer.
    pub(crate) fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "file.get" => Ok(self.document()),
            "file.previewImport" => kition_table_import::preview(params).map_err(error),
            "file.runImport" => kition_table_import::run(&mut self.file, self.doc.document_id, &self.name, params).map_err(error),
            "ai.prepare" => kition_table_ai::prepare(&self.file, params).map_err(error),
            "ai.apply" => kition_table_ai::apply(&mut self.file, &self.doc, params).map_err(error),
            "change.list" => self.changes_since(params),
            "file.read" => inspect::read(&self.file, params),
            "preview.show" => preview::show(&self.file, params).map(|(shown, answer)| {
                self.shown = shown;
                self.revision += 1;
                answer
            }),
            _ => kition_table_api::handle(&mut self.file, &self.doc, method, params).map_err(api_error),
        }
    }

    /// The work of an agent's command (`work`, one or several requests through
    /// [`TableDocument::dispatch`]) as one undo step, with the bookkeeping of
    /// [`TableDocument::run`]; when it makes `several` requests, a failure puts the document back
    /// as it was before the first ([`TableDocument::grouped`]).
    pub(crate) fn run_steps(&mut self, several: bool, work: impl FnOnce(&mut Self) -> Result<Value, String>) -> Result<Value, String> {
        let before = self.file.kdm_state_version();
        self.file.take_last_change();
        let result = self.grouped(several, work);
        self.file.take_last_change();
        let after = self.file.kdm_state_version();
        self.grid.note(&before, &after, None);
        if after != before {
            self.revision += 1;
            let persons = self.file.undo_scope() == UndoScope::Person;
            let passed = self.file.take_passed_steps();
            let _ = passed;
            if persons && undoable(self.file.origin()) { self.history.edited() } else { self.history.left() }
        }
        result
    }

    /// Runs `work` as one undo step; when it makes `several` writes, a failure takes back the ones
    /// made before it, and what could be undone and redone before still can. Several writes that
    /// could not be taken back are not begun, and when taking them back fails, the answer says that
    /// they stay.
    fn grouped(&mut self, several: bool, work: impl FnOnce(&mut Self) -> Result<Value, String>) -> Result<Value, String> {
        if let Err(failure) = self.file.begin_undo_group() {
            return if several { Err(error(failure)) } else { work(self) };
        }
        let start = several.then(|| (self.file.kdm_state_version(), self.file.before_group()));
        let result = work(self);
        let Some((_, before)) = start.filter(|(version, _)| result.is_err() && self.file.kdm_state_version() != *version) else {
            self.file.end_undo_group();
            return result;
        };
        let Err(failure) = self.file.cancel_undo_group(before) else { return result };
        self.file.end_undo_group();
        result.map_err(|refused| {
            format!("{}. What was written before that stays: it could not be taken back ({}).", refused.trim_end_matches('.'), error(failure))
        })
    }

    /// [`TableDocument::call`] as the file's current origin.
    fn run(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        let before = self.file.kdm_state_version();
        self.file.take_last_change();
        let undo_or_redo = matches!(method, "history.undo" | "history.redo");
        let result = if undo_or_redo || READ_METHODS.contains(&method) {
            self.dispatch(method, params)
        } else {
            self.grouped(method == "file.runImport", |document| document.dispatch(method, params))
        };
        let change = self.file.take_last_change();
        let after = self.file.kdm_state_version();
        self.grid.note(&before, &after, change.as_ref());
        let moved = after != before;
        if moved {
            self.revision += 1;
        }
        let done = result.as_ref().is_ok_and(|answer| answer["done"] == Value::Bool(true));
        // The saved state follows the person's steps; an agent's step or undo (KitModel M12a) is a
        // change the person's undo does not revert.
        let persons =
            if undo_or_redo { undo_scope(params, self.file.undo_scope()) == UndoScope::Person } else { self.file.undo_scope() == UndoScope::Person };
        let passed = self.file.take_passed_steps();
        if undo_or_redo && persons {
            self.history.pass(method == "history.undo", passed);
        }
        match method {
            "history.undo" if done && persons => self.history.undone(),
            "history.redo" if done && persons => self.history.redone(),
            _ if !moved => {}
            _ if !undo_or_redo && persons && undoable(self.file.origin()) => self.history.edited(),
            _ => self.history.left(),
        }
        if undo_or_redo && moved {
            self.stepped();
        }
        let mut result = result?;
        address::answer(&self.file, method, &mut result);
        let change = match change {
            Some(change) => change_json(&self.doc.document_id.to_string(), self.file.origin(), &change),
            None => Value::Null,
        };
        Ok(json!({ "result": result, "change": change }))
    }

    /// After an undo or a redo: a document that holds what its file holds again is saved, whoever's
    /// step was taken back (engine contract E4), so that a failed agent call that is taken back
    /// leaves the agent's earlier steps to undo (KHP A53). Read at the objects written since the
    /// save; the times a write leaves on them are no content (`KitModel` M4d).
    fn stepped(&mut self) {
        if !self.history.unsaved() {
            return;
        }
        let Some(saved) = &self.saved_version else { return };
        if self.file.kdm_state().diff_since(saved).is_ok_and(|diff| diff.is_empty()) {
            self.history.saved = Some(self.history.step);
        }
    }

    /// `change.list`: the records created, updated, and deleted since `params.version` (base64 of
    /// a version [`TableDocument::version`] answered; empty for every change), each with the origin
    /// of the write that made it, and the current version.
    pub fn changes_since(&self, params: &Value) -> Result<Value, String> {
        let since = decode_version(params["version"].as_str().unwrap_or_default())?;
        let changes = self.file.record_changes_since(&since).map_err(error)?;
        let list = |items: &[kition_table_file::RecordChange]| serde_json::to_value(items).unwrap_or_else(|_| json!([]));
        Ok(json!({
            "version": base64::engine::general_purpose::STANDARD.encode(self.version()),
            "created": list(&changes.created),
            "updated": list(&changes.updated),
            "deleted": list(&changes.deleted),
        }))
    }

    /// The document as the runtime's `GET /data-documents/{id}` answers it.
    pub fn document(&self) -> Value {
        let info = self.file.info().ok();
        let base = self.name.rsplit('/').next().unwrap_or(&self.name);
        let stem = base.strip_suffix(".ktable").unwrap_or(base);
        let title = info.as_ref().map(|info| info.title.clone()).filter(|title| !title.is_empty()).unwrap_or_else(|| stem.to_owned());
        let mut document = json!({
            "id": self.doc.document_id,
            "userId": self.doc.user_id,
            "workspaceRoot": "",
            "path": self.name,
            "title": title,
            "description": "",
            "icon": "",
            "meta": null,
            "createdAt": info.as_ref().map_or(0, |info| info.created_at),
            "updatedAt": info.as_ref().map_or(0, |info| info.updated_at),
            "tables": tables_of(&self.doc, &self.file),
            "dashboards": dashboards_of(&self.file),
        });
        // The base's colour as stored, `{"preset": "<tone>"}`; left out when it has none.
        if let Some(color) = self.file.base_object().and_then(|base| self.file.kdm_state().get(base, "color").ok()).filter(Value::is_object) {
            document["color"] = color;
        }
        document
    }

    /// The KDM state's version.
    pub fn version(&self) -> Vec<u8> {
        self.file.kdm_state_version().encode()
    }

    /// The changes a KDM state at `since` lacks (every change when `since` is empty).
    pub fn export_changes(&self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(error)? };
        self.file.export_kdm_state_changes(&since).map_err(error)
    }

    /// Imports another KDM state's changes (never an undo step); answers the damage
    /// (`{"kind":"full"}` when the document changed, else `{"kind":"none"}`) and queues the
    /// change for [`TableDocument::take_imported`].
    pub fn import_changes(&mut self, changes: &[u8]) -> Result<Value, String> {
        let before = self.file.kdm_state_version();
        let imported = self.file.import_kdm_state_changes(changes).map_err(error)?;
        let after = self.file.kdm_state_version();
        self.grid.note(&before, &after, Some(&imported.change));
        if after == before {
            return Ok(json!({ "kind": "none" }));
        }
        self.revision += 1;
        self.history.left();
        if imported.change != TableChange::default() {
            let mut value = change_json(&self.doc.document_id.to_string(), &import_origin(), &imported.change);
            value["documentPath"] = Value::from(self.name.clone());
            self.imported.push(value);
        }
        Ok(json!({ "kind": "full" }))
    }

    /// Takes a draft's changes (another KDM state of this document, forked from it, as kit-editor's
    /// drafts are) in as one step of the person's undo recorded as `origin`
    /// ([`TableFile::merge_kdm_state_changes`]); answers `{damage, summary, scope}`, the summary the
    /// comparison of the document's states before and after, without the times a write stamps
    /// (bookkeeping fields, `KitModel` M4d; `mergeChanges`, as kition-sdk's `export_kit_session!`
    /// answers it). A draft that conflicts with what changed since is refused.
    pub fn merge_changes(&mut self, changes: &[u8], origin: &Origin) -> Result<Value, String> {
        let before_state = self.file.kdm_state().state_json().map_err(error)?;
        let before = self.file.kdm_state_version();
        let (change, scope) = self.file.merge_kdm_state_changes(changes, origin).map_err(error)?;
        // The engine's history follows the scope the KDM state recorded the step in (the person's).
        let damage = self.took(&before, &change, scope == Some(UndoScope::Person));
        let after_state = self.file.kdm_state().state_json().map_err(error)?;
        Ok(json!({
            "damage": damage,
            "summary": kition_kdm::diff::diff_states(&before_state, &after_state).without_bookkeeping(self.file.kdm_state().schema()).to_json(),
            "scope": scope.map(UndoScope::as_str),
        }))
    }

    /// What merging a draft's changes would change in the document now, as `StateDiff` JSON
    /// (`compareChanges`), the kit's repair of the merge included
    /// ([`TableFile::compare_kdm_state_changes`]); nothing changes. Refuses what the merge refuses.
    pub fn compare_changes(&self, changes: &[u8]) -> Result<Value, String> {
        Ok(self.file.compare_kdm_state_changes(changes).map_err(error)?.to_json())
    }

    /// Writes the state `snapshot` holds (a snapshot or the content of this document, as a
    /// checkpoint keeps it) over the document as one change of `origin`, one step of the person's
    /// undo unless `origin` is `system` or `import` (`restoreState`, the protocol's
    /// `kdmState/restore`); answers the damage. Refuses a snapshot of another document.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Value, String> {
        let earlier = kition_kdm::KdmState::load(kition_table_file::kdm::schema(), snapshot, kition_table_file::ids::actor()).map_err(error)?;
        if earlier.doc_id() != self.file.kdm_state().doc_id() {
            return Err("the snapshot holds another document".into());
        }
        let now = kition_kit::session::state(self.file.kdm_state()).map_err(error)?;
        let then = kition_kit::session::state(&earlier).map_err(error)?;
        if now == then {
            return Ok(json!({ "kind": "none" }));
        }
        let schema = kition_table_file::kdm::schema();
        let before = self.file.kdm_state_version();
        let ((), change) = self
            .file
            .transact_as(origin, |tx| {
                kition_kit::session::write_state(tx, &schema, &now, &then).map_err(|err| kition_table_file::TableFileError::Kdm(err.to_string()))
            })
            .map_err(error)?;
        Ok(self.took(&before, &change, undoable(origin)))
    }

    /// After a write outside [`TableDocument::call`] (a merge, a restore) from `before`: the
    /// grid, the revision and the edit history follow; answers the damage.
    fn took(&mut self, before: &Version, change: &TableChange, step: bool) -> Value {
        let after = self.file.kdm_state_version();
        self.grid.note(before, &after, Some(change));
        if after == *before {
            return json!({ "kind": "none" });
        }
        self.revision += 1;
        if step {
            self.history.edited()
        } else {
            self.history.left()
        }
        json!({ "kind": "full" })
    }

    /// What changed since the KDM state version `since` (a receipt, `KdmState::changes_since`):
    /// `{"changes": StateDiff}`, or `{"changes": null, "unavailable": "<why>"}` when the KDM state's
    /// log does not hold `since` (`changesSince`, as kition-sdk's `export_kit_session!` answers it).
    pub fn receipt_since(&self, since: &[u8]) -> Value {
        let kdm_state = self.file.kdm_state();
        let since = if since.is_empty() { Ok(Version::empty()) } else { Version::decode(since) };
        match since.and_then(|since| kdm_state.changes_since(&since)) {
            Ok(changes) => json!({ "changes": changes.to_recorded_json(kdm_state.schema()) }),
            Err(err) => json!({ "changes": null, "unavailable": err.to_string() }),
        }
    }

    /// An agent's reply with every object id it holds named by its tool id (KitObjectModel OM9;
    /// `modelReply`); unchanged when the schema declares no tool ids or the reply names no object.
    /// The editor sends every `ai/inspect`, `document/check` and `ai/run` reply through it, so the
    /// tool ids are read only at the objects the reply names (`ToolIds::show_reply`), never for the
    /// whole table per call.
    pub fn model_reply(&self, value: &Value) -> Value {
        kition_kdm::tool_ids::ToolIds::show_reply(self.file.kdm_state(), value)
    }

    /// The blank document a person starts (Kition Desktop's New table, through the page module's
    /// `createBlankDocument`): the starter table with its `BLANK_TABLE_RECORDS` empty records to type into
    /// and none of its fields required. [`KitDocument::create`] makes the starter table alone.
    pub fn create_blank(name: &str) -> Result<Self, String> {
        Self::new_document(name, &blank_table_seed("Table"))
    }

    /// A new document named `name` (its title the name without `.ktable`) with the table `seed`
    /// describes, written as the `system:create` origin.
    fn new_document(name: &str, seed: &kition_table_api::tables::TableSeed) -> Result<Self, String> {
        let base = name.rsplit('/').next().unwrap_or(name);
        let title = base.strip_suffix(".ktable").unwrap_or(base).trim();
        let options = CreateOptions { title: if title.is_empty() { "Untitled table".to_owned() } else { title.to_owned() }, ..Default::default() };
        let mut file = TableFile::create_in_memory(&options).map_err(error)?;
        file.set_origin(Origin::system("create"));
        add_table(&mut file, seed).map_err(error)?;
        Ok(Self::from_file(file, name))
    }

    /// Runs a command ([`KitDocument::execute`]) as `origin` (a person, an agent, an extension)
    /// instead of the editor's person: the KDM state records the write as theirs. An `agent`
    /// origin's call is an agent's: in the published form, refused the editor's commands
    /// (`agent.editorOnly`); any other origin's is in the editor's form.
    pub fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        let previous = self.file.origin().clone();
        self.file.set_origin(origin.clone());
        let answer = self.execute(command, params);
        self.file.set_origin(previous);
        answer
    }

    /// What a write with `basis` of `command` rests on beyond its premises, as `covered` tells it
    /// (`(object id, fact)`), for the comparison with the independent reading of the handlers.
    #[doc(hidden)]
    pub fn covered_facts(&self, command: &str, params: &Value) -> Result<Vec<(String, String)>, String> {
        if command == common::IMPORT_COMMAND {
            let Some(run) = self.internal_command("file.runImport") else { return Ok(Vec::new()) };
            return place::facts(
                &self.file,
                &run,
                &agent_write::stable(&self.file, &common::import_declared(&self.file, params, self.doc.document_id)),
            );
        }
        let Some(command) = self.internal_command(command) else { return Ok(Vec::new()) };
        place::facts(&self.file, &command, params)
    }

    /// Arranges a view for the editor (`gridOpen`): `{tableId, viewId?, config?, query?,
    /// collapsed?, zone?}`, where `config` is the view's config as the editor holds it, `query` its
    /// search, `collapsed` its collapsed group ids and `zone` the page's time zone (as `gridAxes`
    /// takes it), whose days the filter reads. Answers the axis (`kition_table_arrange::axis`,
    /// format v2).
    pub fn grid_open(&mut self, params: &Value) -> Result<Vec<u8>, String> {
        self.grid.open(&self.file, params)
    }

    /// Which cells of a run of the editor's arrangement's rows hold its search (`gridHits`):
    /// `{epoch, from, count, fieldIds}`; answers the hits (`kition_table_arrange::axis`, hits
    /// format v1). An error for an epoch that is not the latest axis.
    pub fn grid_hits(&mut self, params: &Value) -> Result<Vec<u8>, String> {
        self.grid.hits(&self.file, params)
    }

    /// Brings the editor's arrangement to the document's current state (`gridSync`): the new axis,
    /// or no bytes when the axis is the same. An error before `gridOpen`.
    pub fn grid_sync(&mut self) -> Result<Vec<u8>, String> {
        self.grid.sync(&self.file)
    }

    /// How long arranging took (`gridStats`): whole arrangements, relocations and search hits, each with its
    /// count, total, last and longest milliseconds and the records of the last; the last axis's
    /// bytes; the current epoch and shown records; and the grid's bands (`bands`: how many were
    /// made, the latest ones' milliseconds, their bytes).
    pub fn grid_stats(&self) -> Value {
        let mut stats = self.grid.stats();
        stats["bands"] = self.bands.stats();
        stats
    }

    /// The changes imported since the last call, as `table/changed` params (with `documentPath`).
    pub fn take_imported(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.imported)
    }

    /// Every blob the file holds, as a blob section (`(hash, u64 length, bytes)*`).
    pub fn blobs(&self) -> Result<Vec<u8>, String> {
        self.file.all_blobs_section().map_err(error)
    }

    /// The blobs the changes since `since` name (every blob the changes name when `since` is
    /// empty), as a blob section: what a co-editor needs beside [`TableDocument::export_changes`].
    pub fn blobs_since(&self, since: &[u8]) -> Result<Vec<u8>, String> {
        let changes = self.export_changes(since)?;
        self.file.blobs_for_changes(&changes).map_err(error)
    }

    /// Stores a co-editor's blobs (a blob section), before the changes that name them are
    /// imported. Blobs are file bookkeeping, not edits: the document's revision stays.
    pub fn add_blobs(&mut self, section: &[u8]) -> Result<usize, String> {
        self.file.add_blob_section(section).map_err(error)
    }

    /// The KDM state's KDM document id.
    pub fn doc_id(&self) -> String {
        self.file.kdm_state().doc_id().to_string()
    }

    pub fn can_undo(&self) -> bool {
        self.file.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.file.can_redo()
    }

    /// The KDM state as a snapshot (every change, from the empty version): a peer opens it as the
    /// same document with [`TableDocument::open_with_kdm_state`].
    pub fn snapshot(&self) -> Result<Vec<u8>, String> {
        self.export_changes(&[])
    }

    /// Opens a document with the KDM state a host stored for it (engine contract 2), with `blobs`
    /// (a blob section) the attachments its changes name. Empty `bytes` (no file yet: a shared
    /// table opened from its room) open the KDM state alone from `snapshot`.
    ///
    /// A `.ktable` holds its document's content alone, so file `bytes` open as
    /// [`KitDocument::open`] opens them, and a snapshot of the file's own document (the host's
    /// store) takes the file in (`kition_kit::session::take_file`: nothing when it holds the
    /// file's state, else the file's state by object id as one `system` import) and becomes the
    /// document's KDM state, on the stored line of changes. One that holds the file's state opens
    /// the document saved; one that took the file's state in opens it unsaved, since the store
    /// lacks it. A snapshot of another document, or one that is no snapshot, is not the file's
    /// and is left out. The file wins in the comments too: [`Self::open_with_kdm_state_keeping`]
    /// keeps the stored ones when the file is unchanged since.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, false)
    }

    /// [`Self::open_with_kdm_state`], with `file_unchanged` (the frame's `fileUnchanged`, the fifth
    /// argument of `openWithKdmState`): the file is as it was when the KDM state was stored, so the
    /// KDM state's comment threads and comments are the document's and stay
    /// (`kition_kit::session::take_file_keeping_comments`). A commenter's live there alone, since
    /// a read-only document's file is never written (Kit UI protocol UI-R7). A file changed since
    /// wins whole, its comments with it.
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        if bytes.is_empty() {
            let mut file = TableFile::create_from_kdm_state_in_memory(snapshot).map_err(error)?;
            if !blobs.is_empty() {
                file.add_blob_section(blobs).map_err(error)?;
            }
            return Ok(Self::from_file(file, name));
        }
        let mut doc = Self::open(name, bytes)?;
        if snapshot.is_empty() {
            return Ok(doc);
        }
        let merged = (|| {
            let mut stored =
                kition_kdm::KdmState::load(kition_table_file::kdm::schema(), snapshot, kition_table_file::ids::actor()).map_err(error)?;
            if stored.doc_id() != doc.file.kdm_state().doc_id() {
                return Err("another document".to_owned());
            }
            if !blobs.is_empty() {
                doc.file.add_blob_section(blobs).map_err(error)?;
            }
            let took = if file_unchanged {
                kition_kit::session::take_file_keeping_comments(&mut stored, doc.file.kdm_state())
            } else {
                kition_kit::session::take_file(&mut stored, doc.file.kdm_state())
            }
            .map_err(error)?;
            doc.file.adopt_kdm_state(stored).map_err(error)?;
            Ok(took)
        })();
        match merged {
            Ok(took) => {
                // The version is one of the stored line of changes now. When the stored KDM state took
                // the file's state, the store lacks it: no version is saved. The editor reads the
                // document whole when it opens: nothing to queue.
                doc.saved_version = (!took).then(|| doc.file.kdm_state_version());
                if took {
                    doc.history.left();
                }
                Ok(doc)
            }
            // Another document's snapshot, or none: the file as it is.
            Err(_) => Self::open(name, bytes),
        }
    }

    /// Undoes the person's last step: `done` is `false`, not an error, when there is none; the
    /// damage is `{"kind":"full"}` when something changed, else `{"kind":"none"}`.
    pub fn undo(&mut self) -> Result<(bool, Value), String> {
        self.step(true)
    }

    /// Redoes the person's last undone step, answered as [`TableDocument::undo`] answers.
    pub fn redo(&mut self) -> Result<(bool, Value), String> {
        self.step(false)
    }

    fn step(&mut self, undo: bool) -> Result<(bool, Value), String> {
        let done = self.file.can_step_in(UndoScope::Person, undo);
        if done {
            let command = if undo { "edit.undo" } else { "edit.redo" };
            self.execute(command, json!({ "scope": "person" }))?;
        }
        Ok((done, json!({ "kind": if done { "full" } else { "none" } })))
    }
}

/// A command's title, words a person reads and command search matches (KHP A5c); `method` is the
/// command id.
fn title(method: &str) -> &'static str {
    match method {
        "file.get" => "Read the document",
        "table.list" => "List tables",
        "table.add" => "Create a table",
        "table.set" => "Update a table",
        "table.delete" => "Delete a table",
        "field.list" => "List fields",
        "field.add" => "Create a field",
        "field.set" => "Update a field",
        "field.delete" => "Delete a field",
        "field.duplicate" => "Duplicate a field",
        "field.linkCandidates" => "Find records to link",
        "tableView.list" => "List views",
        "tableView.add" => "Create a view",
        "tableView.set" => "Update a view",
        "tableView.delete" => "Delete a view",
        "tableView.getFilterTree" => "Read a view's filter",
        "tableView.setFilterTree" => "Set a view's filter",
        "tableView.getSorts" => "Read a view's sorts",
        "tableView.setSorts" => "Set a view's sorts",
        "tableView.getGroups" => "Read a view's groups",
        "tableView.setGroups" => "Set a view's groups",
        "tableView.setConfig" => "Change a view's row height or frozen columns",
        "tableView.listFields" => "List a view's field settings",
        "tableView.setField" => "Show, hide, resize or move a field in a view",
        "record.list" => "List records",
        "record.add" => "Create a record",
        "record.set" => "Update a record",
        "record.delete" => "Delete a record",
        "record.history" => "Read a record's history",
        "record.bulkDelete" => "Delete many records",
        "record.bulkCopy" => "Copy records",
        "recordLink.list" => "List a record's links",
        "recordLink.replace" => "Set a record's links",
        "recordLink.delete" => "Remove a record's links",
        "file.importCsv" => "Import CSV text into a table",
        "edit.transact" => "Run record and field operations as one step",
        "history.undo" => "Undo a step",
        "history.redo" => "Redo a step",
        "history.state" => "Read whether undo and redo are possible",
        "dashboard.list" => "List dashboards",
        "dashboard.set" => "Create or replace a dashboard",
        "dashboard.delete" => "Delete a dashboard",
        "attachment.add" => "Store an attachment",
        "attachment.get" => "Read an attachment",
        "file.previewImport" => "Preview a file import",
        "file.runImport" => "Import a file into a table",
        "ai.prepare" => "Prepare an AI field run",
        "ai.apply" => "Write an AI field's results",
        "change.list" => "List the records changed since a version",
        "file.read" => "Read a table's or a view's records",
        "preview.show" => "Show a table, view or dashboard in the picture",
        _ => "",
    }
}

/// An agent command's title.
fn agent_title(id: &str) -> &'static str {
    match id {
        "edit.undo" => "Undo",
        "edit.redo" => "Redo",
        "field.move" => "Move fields",
        "record.add" => "Create records",
        "record.set" => "Update records",
        "record.delete" => "Delete records",
        "record.move" => "Move records",
        "record.duplicate" => "Duplicate records",
        "dashboard.add" => "Create a dashboard",
        "dashboard.set" => "Update a dashboard",
        "file.import" => "Import a CSV, TSV or workbook file",
        other => title(other),
    }
}

/// What a command does, for people and models choosing one (kition-sdk `check_commands`); `method`
/// is the command id.
fn describe(method: &str) -> &'static str {
    match method {
        "edit.undo" => {
            "Takes back the last step of one scope, the person's or the agent's (by default the caller's own); the other scope's later steps stay."
        }
        "edit.redo" => "Puts back the last undone step of one scope (by default the caller's own).",
        "file.get" => {
            "Reads the document's title, every table with its fields and views, and its dashboards' ids and titles, without changing anything."
        }
        "table.list" => {
            "Lists every table with its id, name, title, fields (ids, names, types, options) and views; start here to learn the ids and field names other calls need."
        }
        "table.add" => {
            "Creates a table from a title and optionally its fields (each with a type and options) and views; without fields it gets a primary text field Title, without views a grid view All. Answers the table with its ids."
        }
        "table.set" => "Changes a table's title, description, metadata or primary field; its fields and records stay as they are.",
        "table.delete" => "Deletes a table with its fields, records and views, and every link to or from its records.",
        "field.list" => "Lists a table's fields (columns) in order, with their ids, names, types and options.",
        "field.add" => {
            "Adds a field (column) to a table: its title, its type (text, number, singleSelect, date, linkToRecord, formula, ai, ...) and the options that type reads; answers the field with its id and name."
        }
        "field.set" => {
            "Changes a field's title, type, options, formula, AI prompt, flags or primary status; values already stored stay as they are when the type changes."
        }
        "field.delete" => "Deletes a field and its values from every record.",
        "field.duplicate" => {
            "Adds a copy of a field's definition (type, options, formula) next to it, titled with \"copy\"; the copy starts with no values."
        }
        "field.linkCandidates" => {
            "Searches the records a linkToRecord field can link to (in its target table) by their display text, for choosing link values; changes nothing."
        }
        "tableView.list" => "Lists a table's views (grid, kanban, calendar, gallery) with their ids, types and configuration.",
        "tableView.add" => {
            "Creates a view of a table with a title, a type (grid, kanban, calendar or gallery) and a configuration; answers the view with its id."
        }
        "tableView.set" => "Renames a view, changes its type, or replaces its configuration.",
        "tableView.delete" => "Deletes a view; the table's data is not affected.",
        "tableView.getFilterTree" => "Reads a view's filter as a tree of and/or groups of field conditions (null when it has none).",
        "tableView.setFilterTree" => "Replaces a view's filter conditions with a tree of and/or groups of field conditions.",
        "tableView.getSorts" => "Reads a view's sort order: the fields and directions, first to last.",
        "tableView.setSorts" => "Replaces a view's sort order with a list of fields and directions.",
        "tableView.getGroups" => "Reads how a view groups its records: the fields and directions.",
        "tableView.setGroups" => "Replaces how a view groups its records with a list of fields and directions.",
        "tableView.setConfig" => {
            "Changes a view's row height or frozen column count, keeping the rest of its configuration; answers the whole configuration."
        }
        "tableView.listFields" => {
            "Lists the per-field settings a view stores (visibility, width, position, frozen); fields without settings show with the defaults."
        }
        "tableView.setField" => "Shows, hides, resizes, moves or freezes one field in one view.",
        "record.list" => "Reads a table's records (rows) with their values keyed by field name, a page at a time (limit, offset), with the total.",
        "record.add" => {
            "Adds one record to a table with values keyed by field name (not title); a key that names no field is refused and nothing is written. Answers the record with its id and rowKey."
        }
        "record.set" => {
            "Changes values of one record, keyed by field name (null clears one); fields not named keep their values, and a key that names no field is refused, changing nothing."
        }
        "record.delete" => "Deletes one record and its links.",
        "record.history" => {
            "Reads one record's change history, newest first: its creation and each field update, with the values before and after, who made it and when."
        }
        "record.bulkDelete" => "Deletes many records at once by rowKey, as one step; answers how many went and which keys named no record.",
        "record.bulkCopy" => "Copies records by rowKey into the same table at a position, as one step; answers the copies' row keys.",
        "recordLink.list" => "Reads the records one record links to through a linkToRecord field, as row keys and display text.",
        "recordLink.replace" => "Sets the records one record links to through a linkToRecord field, replacing its current links.",
        "recordLink.delete" => "Removes some of one record's links in a linkToRecord field, by the linked records' row keys.",
        "file.importCsv" => {
            "Adds one record per row of CSV text to an existing table; the header row names fields by title or name, and other columns are left out."
        }
        "edit.transact" => {
            "Runs several record and field operations (set cells, create, delete or move records, move fields) as one atomic step that undoes together; a values key that names no field refuses the whole call."
        }
        "history.undo" => {
            "Takes back the last step of one scope (person or agent; by default the caller's own) and answers what it changed, as edit.undo does."
        }
        "history.redo" => "Puts back the last undone step of one scope (by default the caller's own) and answers what it changed, as edit.redo does.",
        "history.state" => "Reads whether there is a step to undo and a step to redo.",
        "dashboard.list" => "Lists the dashboards with their ids, titles, layout and widgets.",
        "dashboard.set" => {
            "Creates or replaces a dashboard by its id: its title, source table, layout and widgets (charts, numbers, lists over tables)."
        }
        "dashboard.delete" => "Deletes a dashboard; tables are not affected.",
        "attachment.add" => {
            "Stores a file's bytes (base64) in the document; answers the attachment value (url, name, type, size) to put in an attachment field's list."
        }
        "attachment.get" => "Reads an attachment's bytes (base64), name and type by its blob hash.",
        "file.previewImport" => {
            "Parses a CSV, TSV or spreadsheet file given as base64 and answers its sheets, detected columns and types and sample rows, without changing anything."
        }
        "file.runImport" => {
            "Imports a file given as base64 into a new or existing table, with write mode, schema mode, unique key and field overrides."
        }
        "ai.prepare" => "Builds the prompts an AI field's run needs for one record or several, for the host to send to a model; changes nothing.",
        "ai.apply" => "Writes what the host's model generated (text, images or errors per record) into an AI field.",
        "change.list" => "Reads the records created, updated and deleted since a version, with who made each change.",
        "file.read" => {
            "Reads the records of one table, or of one view (only those its filter keeps, in its order), with their ids and values under the field names, a page at a time; changes nothing."
        }
        "file.export" => {
            "Answers one table as a CSV or Markdown file's bytes (base64, in data) for the host to write as a new file, without changing anything."
        }
        "file.inspect" => {
            "Reads the whole file: its tables with their fields, views, record counts and first records, and its dashboards; changes nothing."
        }
        "file.properties" => {
            "Reads the file's facts (how many tables, fields, records, views and dashboards it holds) as { facts, metadata }; a table file has no metadata to change. Changes nothing."
        }
        "file.import" => {
            "Brings a CSV, TSV or workbook (XLSX, XLSM, XLS, ODS) file into the document as a new table, the fields' types read from the file. An import is one undo step."
        }
        "file.outline" => {
            "Lists the file's tables and dashboards as its outline, each with its id, its title, what it is and the place the editor opens the file at; changes nothing."
        }
        "file.render" => {
            "Draws the table, a view, some of its rows, a field, one record's cell or a dashboard as the editor shows them, as a PNG at a scale up to 2, such as the target a diagnostic names; changes nothing."
        }
        "preview.show" => {
            "Picks what the document's picture (its renders and previews) shows: a table with its first view, a view, or a dashboard; without parameters, what the editor opens (the first table's first view)."
        }
        _ => "",
    }
}

fn command(id: &str, title: &str, params: Option<String>, mutates: bool) -> KitCommand {
    KitCommand {
        id: id.to_owned(),
        title: title.to_owned(),
        // No word that names a file or folder (`path`, `file`, …): the headless host would take the
        // command for one that reads files and leave it out.
        params,
        // The parameters as a `ParameterSchemaSpec` (KHP A5, A6), from the request types.
        schema: agent::input_schema(id),
        output_schema: agent::output_schema(id),
        description: describe(id).into(),
        mutates,
        enabled: true,
        reads: acts::reads(id),
        targets: acts::targets(id),
        notation_required: acts::REQUIRED_PUBLISHED.contains(&id),
        ..Default::default()
    }
}

impl TableDocument {
    /// Each command's parameter schema, as the catalogue offers it to agents; read once, since a
    /// command's parameters do not change with the document.
    fn parameter_schemas(&self) -> &'static std::collections::HashMap<String, Value> {
        static SCHEMAS: std::sync::OnceLock<std::collections::HashMap<String, Value>> = std::sync::OnceLock::new();
        SCHEMAS.get_or_init(|| self.internal_commands().into_iter().filter_map(|command| Some((command.id, command.schema?))).collect())
    }

    /// The engine's commands as the editor runs them: its integer ids and field names, the schema
    /// of each request ([`agent::input_schema`]).
    pub(crate) fn internal_commands(&self) -> Vec<KitCommand> {
        let mut commands = vec![command("edit.undo", "Undo", None, true), command("edit.redo", "Redo", None, true)];
        for (method, route) in DOCUMENT_METHODS.iter().chain(METHODS) {
            let mut params = format!("the params of the data-document route {route}: its ids (tableId, …), query values, and body fields");
            if !READ_METHODS.contains(method) {
                params.push_str("; asOrigin? (system:<name>) writes as a host feature, outside the undo history");
            }
            commands.push(command(method, title(method), Some(params), !READ_METHODS.contains(method)));
        }
        for (method, params) in ENGINE_PARAMS {
            let mut params = (*params).to_owned();
            if !READ_METHODS.contains(method) {
                params.push_str("; asOrigin? (system:<name>) writes as a host feature");
            }
            commands.push(command(method, title(method), Some(params), !READ_METHODS.contains(method)));
        }
        // Its parameters are in its schema alone: kition-headless once read a `target` named in a
        // command's notes as a file.
        commands.push(command(preview::RENDER_COMMAND, "Render a preview image", None, false));
        commands.push(command(outline::OUTLINE_COMMAND, "List the file's tables and dashboards as its outline", None, false));
        commands.push(command(
            export::EXPORT_COMMAND,
            "Export a table as a CSV or Markdown file",
            Some("{format (csv or md), tableId?}: one table as CSV or Markdown, base64, for the host to write".into()),
            false,
        ));
        commands.push(command(common::INSPECT_COMMAND, "Read the whole file", None, false));
        commands.push(command(common::PROPERTIES_COMMAND, "Read the file's facts", None, false));
        commands.push(command(common::IMPORT_COMMAND, "Import a CSV, TSV or workbook file as a new table", None, true));
        kition_kit::files::declare(&mut commands, files::FILES);
        params::declare(&mut commands);
        commands
    }

    /// The engine's commands as the editor runs them ([`TableDocument::internal_commands`]), for
    /// the tests of what each request rests on.
    #[doc(hidden)]
    pub fn editor_commands(&self) -> Vec<KitCommand> {
        self.internal_commands()
    }

    /// What the editor's request `command` with `params` rests on ([`place::under`]): what an
    /// agent's command rests on is made of these.
    #[doc(hidden)]
    pub fn editor_under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        if command == place::RAW_CELL {
            return place::raw_cell(&self.file, params).map(Some);
        }
        if command == common::IMPORT_COMMAND {
            // `file.import` is one request, the same on every path: the `file.runImport` it makes.
            return self.agent_under(command, params);
        }
        let Some(command) = self.internal_command(command) else { return Ok(None) };
        place::under(&self.file, &command, params)
    }

    /// [`TableDocument::editor_under`]'s `covered`.
    #[doc(hidden)]
    pub fn editor_covered(&self, command: &str, params: &Value, objects: &[kition_kit::CoveredAsk]) -> Result<Option<kition_kit::CoveredAt>, String> {
        let Some(command) = self.internal_command(command) else { return Ok(None) };
        place::covered(&self.file, &command, params, objects)
    }

    /// The engine's command `id` as the editor runs it.
    fn internal_command(&self, id: &str) -> Option<KitCommand> {
        self.internal_commands().into_iter().find(|command| command.id == id)
    }

    /// A call that names an object no longer here (deleted, or moved to another table since the
    /// agent read it), as its target or inside a value (a sort's field, a link's record), rests on
    /// every object it names, whole: the host then refuses it naming what changed (`deleted`,
    /// `relocated`) instead of the kit's "no such id", `error`.
    fn everything_named(params: &Value, error: String) -> Result<Option<kition_kit::Under>, String> {
        let premises: Vec<kition_kit::Premise> = agent_ids::named(params).into_iter().map(|id| kition_kit::Premise::on(json!(id))).collect();
        if premises.is_empty() {
            return Err(error);
        }
        Ok(Some(kition_kit::Under { premises, ..Default::default() }))
    }

    /// What an agent's command rests on: its requests' [`place::under`], one after the other.
    fn agent_under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        let everything_named = |error: String| Self::everything_named(params, error);
        if command == common::IMPORT_COMMAND {
            if let Some(table) = params.get("table")
                && let Err(error) = agent_ids::local(&self.file, agent_ids::Kind::Table, table, "table")
            {
                return everything_named(error);
            }
            let Some(run) = self.internal_command("file.runImport") else { return Ok(None) };
            return place::under(
                &self.file,
                &run,
                &agent_write::stable(&self.file, &common::import_declared(&self.file, params, self.doc.document_id)),
            );
        }
        let calls = match agent_write::calls(&self.file, command, params) {
            Ok(calls) => calls,
            Err(error) => return everything_named(error),
        };
        let mut merged: Option<kition_kit::Under> = None;
        for (method, body) in calls {
            let Some(spec) = self.internal_command(&method) else { continue };
            // An agent names objects by their stable ids, never by a place: the requests rest on
            // those ids, not on the windows an editor's integer would name.
            let body = agent_write::stable(&self.file, &body);
            let Some(under) = place::under(&self.file, &spec, &body)? else { continue };
            merged = Some(match merged {
                None => under,
                Some(mut all) => {
                    all.objects.extend(under.objects);
                    all.premises.extend(under.premises);
                    all.within.extend(under.within);
                    if all.covers.is_none() {
                        all.covers = under.covers;
                    }
                    all
                }
            });
        }
        // Which operators a condition may have, and what it compares, follow its field's kind.
        if matches!(command, "tableView.add" | "tableView.set")
            && let (Some(filter), Some(under)) = (params.get("filter"), &mut merged)
        {
            under.premises.extend(
                agent_write::filter_fields(&self.file, filter)
                    .into_iter()
                    .map(|field| kition_kit::Premise::on(json!(field)).fields(["~filterKind"]).positions(Vec::<String>::new())),
            );
        }
        Ok(merged)
    }
}

impl TableDocument {
    /// The file's bytes as every host takes them ([`KitDocument::save`]). Like `save`, it leaves
    /// the document unsaved until `mark_saved`.
    pub fn saved_bytes(&self) -> Result<Vec<u8>, String> {
        self.save(None)
    }
}

impl TableDocument {
    /// Whether the call running now is an agent's: the host's gate says so (the headless kit), or
    /// the origin it runs as ([`TableDocument::execute_as`]: a step of the open editor's `ai/run`,
    /// a model batch's command), where no gate is set.
    pub(crate) fn for_agent(&self) -> bool {
        kition_kit::dispatch::role() == Some(kition_kit::dispatch::Role::Agent) || self.file.origin().kind == OriginKind::Agent
    }

    fn run_command(&mut self, command: &str, params: Value) -> Result<Value, String> {
        // The shared comment commands (`kition_kit::comments`, the table's anchor): one form for
        // the editor and agents.
        if kition_kit::comments::COMMANDS.contains(&command) {
            return self.comment_command(command, &params);
        }
        // An agent's call, and anyone's through the headless kit, takes the commands in the form
        // the catalogue publishes; the calls of the editor's own person and host keep theirs.
        let published = self.for_agent() || kition_kit::dispatch::role().is_some();
        if agent_write::NEW_COMMANDS.contains(&command) || (published && agent_write::offered(command)) {
            if let Some(schema) = agent_write::input_schema(command) {
                kition_kit::schema::refuse_unknown(command, &schema, &params)?;
                // Every member, at any depth, in the declared form, as the headless host's gate
                // checks it: a value the command does not understand (a member it does not name,
                // a list for an object, a word outside its choices) is refused, not dropped or
                // read as a default, also where no host gate runs (the editor page).
                if let Some(members) = params.as_object() {
                    let errors = kition_kit::schema::param_errors(&schema, members);
                    if !errors.is_empty() {
                        return Err(kition_kit::schema::refusal(&errors));
                    }
                }
            }
            return self.run_agent(command, &params);
        }
        // A key the command's schema does not name is refused, naming it (platform rule E7a).
        if let Some(schema) = self.parameter_schemas().get(command) {
            kition_kit::schema::refuse_unknown(command, schema, &params)?;
        }
        if published && command == export::EXPORT_COMMAND {
            let answer = export::export(&self.file, &export::from_published(&self.file, &params)?)?;
            return Ok(export::to_published(&self.file, answer));
        }
        let params = if let Some(declared) = self.internal_commands().iter().find(|c| c.id == command) {
            address::normalize(&self.file, declared, &params)?
        } else {
            params
        };
        if command == export::EXPORT_COMMAND {
            return export::export(&self.file, &params);
        }
        if command == preview::RENDER_COMMAND {
            return preview::render(&self.file, &params);
        }
        if command == outline::OUTLINE_COMMAND {
            return outline::outline(&self.file);
        }
        if command == common::INSPECT_COMMAND {
            return self.inspect();
        }
        if command == common::PROPERTIES_COMMAND {
            return common::properties(&self.file, &params);
        }
        if command == common::IMPORT_COMMAND {
            let request = common::import_request(&self.file, &params, self.doc.document_id)?;
            return self.call("file.runImport", &request);
        }
        let method = match command {
            "edit.undo" => "history.undo",
            "edit.redo" => "history.redo",
            other if known_method(other) => other,
            _ => return Err(format!("unknown command: {command}")),
        };
        self.call(method, &params)
    }
}

impl TableDocument {
    /// A comment command ([`comments`]): `comment.list` reads; a write is one transaction of the
    /// caller, written as them at the time of the page's clock, one undo step of theirs.
    fn comment_command(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        if command == "comment.list" {
            return comments::list(&self.file, params).map_err(String::from);
        }
        let origin = self.file.origin().clone();
        let unnamed = origin.kind == OriginKind::Person && origin.principal == SESSION_PERSON;
        let by = if unnamed { Origin::person(COMMENT_PERSON) } else { origin.clone() };
        // The person's name goes on their comments, an agent's own on its.
        let caller = kition_kit::comments::Caller::serving(&by, self.comment_role, self.comment_name.as_deref());
        self.run_steps(false, |doc| {
            let mut refused = None;
            let written = doc.file.transact_as(&origin, |tx| {
                kition_kit::comments::write(tx, command, params, &caller, &comments::TableAnchors).map_err(|failure| {
                    let message = failure.to_string();
                    refused = Some(message.clone());
                    kition_table_file::TableFileError::Invalid(message)
                })
            });
            match written {
                Ok((value, _)) => Ok(value),
                Err(failure) => Err(refused.unwrap_or_else(|| error(failure))),
            }
        })
    }
}

impl TableDocument {
    /// What a call rests on, its objects by the object ids the engine keeps: the host asks it of
    /// the commands it runs for an agent in the form the catalogue publishes ([`agent_write`]);
    /// the others in the editor's.
    fn under_by_object_id(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        if command == place::RAW_CELL {
            return place::raw_cell(&self.file, params).map(Some);
        }
        if agent_write::offered(command) {
            return self.agent_under(command, params);
        }
        let Some(spec) = self.internal_command(command) else { return Ok(None) };
        if command == export::EXPORT_COMMAND && params.get("tableId").is_some_and(|table| table.is_string()) {
            return match export::from_published(&self.file, params) {
                Ok(params) => place::under(&self.file, &spec, &params),
                Err(error) => Self::everything_named(params, error),
            };
        }
        place::under(&self.file, &spec, params)
    }

    /// [`KitDocument::covered`] by the object ids the engine keeps.
    fn covered_by_object_id(
        &self,
        command: &str,
        params: &Value,
        objects: &[kition_kit::CoveredAsk],
    ) -> Result<Option<kition_kit::CoveredAt>, String> {
        if command == common::IMPORT_COMMAND {
            let Some(run) = self.internal_command("file.runImport") else { return Ok(None) };
            return place::covered(
                &self.file,
                &run,
                &agent_write::stable(&self.file, &common::import_declared(&self.file, params, self.doc.document_id)),
                objects,
            );
        }
        if agent_write::offered(command) {
            // The request whose place the host asks about: the first that names one.
            // A call that names an object no longer here rests on every object it names, whole
            // (`agent_under`): its place covers nothing more.
            let Ok(calls) = agent_write::calls(&self.file, command, params) else { return Ok(None) };
            for (method, body) in calls {
                let Some(spec) = self.internal_command(&method) else { continue };
                let body = agent_write::stable(&self.file, &body);
                if let Some(covered) = place::covered(&self.file, &spec, &body, objects)? {
                    return Ok(Some(covered));
                }
            }
            return Ok(None);
        }
        let Some(spec) = self.internal_command(command) else { return Ok(None) };
        if command == export::EXPORT_COMMAND && params.get("tableId").is_some_and(|table| table.is_string()) {
            // A table no longer here covers nothing more than the call names (`everything_named`).
            let Ok(params) = export::from_published(&self.file, params) else { return Ok(None) };
            return place::covered(&self.file, &spec, &params, objects);
        }
        place::covered(&self.file, &spec, params, objects)
    }
}

impl KitDocument for TableDocument {
    fn batch_settler(&self) -> Option<kition_kit::BatchSettler> {
        let created_by = self.file.actor();
        Some(Box::new(move |tx| {
            // What a raw create leaves out and a create gives.
            kition_table_file::kdm::model::settle_created(tx, &created_by).map_err(error)?;
            for view in tx.objects_of_type("View") {
                for (field, value) in tx.map_entries(&view, "widths").map_err(error)? {
                    let width = value.as_f64().ok_or("a column width must be a number")?.round().clamp(40.0, 1200.0) as i64;
                    if value != json!(width) {
                        tx.map_set(&view, "widths", &field, json!(width)).map_err(error)?;
                    }
                }
            }
            Ok(())
        }))
    }

    fn open(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let file = TableFile::open_bytes(bytes).map_err(error)?;
        Ok(Self::from_file(file, name))
    }

    /// A new document with one starter table, as Kition's runtime makes one: no records (the
    /// headless `new`, agents, scripts). A person's New table is [`TableDocument::create_blank`].
    fn create(name: &str, _width: u32, _height: u32) -> Result<Self, String> {
        Self::new_document(name, &default_table_seed("Table"))
    }

    fn width(&self) -> u32 {
        self.size().0
    }

    fn height(&self) -> u32 {
        self.size().1
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn dirty(&self) -> bool {
        self.history.unsaved()
    }

    /// The files of the kit's `resources.lock.json` the table needs and the engine has not got (Kition
    /// platform E9c): Inter, and those of the text laid out so far. The page's first bands do not
    /// wait for the others: their text is left out until its face came.
    fn package_resources(&self) -> Vec<String> {
        kition_kit::resources::paths(kition_kit::resources::FONTS, kition_table_fonts::package_wants())
    }

    fn add_package_resource(path: &str, bytes: Vec<u8>) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path).is_some_and(|file| kition_table_fonts::add_package_font(file, bytes) > 0)
    }

    /// The picture is kept by revision, and one drawn while a font was on its way has no text in it:
    /// it is drawn again. (The editor's bands are drawn for each request.)
    fn resources_came(&mut self) {
        if self.picture.get_mut().take().is_some() {
            self.revision += 1;
        }
    }

    fn render(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        Ok(self.picture()?.render(x, y, scale, width, height))
    }

    fn render_area(&self, x0: i32, y0: i32, x1: i32, y1: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        Ok(self.picture()?.render_area(x0, y0, x1, y1, width, height))
    }

    /// Runs `command`. An agent's command leaves what the picture shows as it was, also when it
    /// fails; only `preview.show`, whose work is moving the picture, keeps its effect. A
    /// person's commands run as they always did.
    fn execute(&mut self, command: &str, params: Value) -> Result<Value, String> {
        let agent = self.for_agent();
        // An agent runs only its own commands and the shared ones it is listed ([`agent_gate`]).
        if agent {
            agent_gate::refuse_outside(command)?;
        }
        if !agent || command == context::MOVES_THE_EDITOR {
            return self.run_command(command, params);
        }
        let kept = self.shown.clone();
        let result = self.run_command(command, params);
        self.shown = kept;
        result
    }

    /// What the picture shows (opaque to hosts).
    fn editor_state(&self) -> Value {
        self.editor_snapshot()
    }

    /// Puts back what [`KitDocument::editor_state`] answered; no edit.
    fn restore_editor_state(&mut self, saved: &Value) -> Result<(), String> {
        self.put_back(saved)
    }

    /// Shows the table or view a call acts in (`part`, by id) and checks `on`'s record and field
    /// ids; a table file keeps no selection and no time ([`context`]). No edit.
    fn set_context(&mut self, context: &kition_kit::CallContext) -> Result<(), String> {
        self.set_call_context(context)
    }

    /// What a call rests on. The host asks it of the commands it runs for an agent, in the
    /// form the catalogue publishes ([`agent_write`]); the others in the editor's.
    /// Every object named by the typed id the guard reads it by ([`guard_ids`]).
    fn under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        Ok(self.under_by_object_id(command, params)?.map(|under| guard_ids::under(&self.file, under)))
    }

    fn derived(&self, ids: &[Value], names: &[String]) -> Result<Vec<kition_kit::DerivedValues>, String> {
        place::derived(&self.file, &guard_ids::ids(ids), names).map(|values| guard_ids::derived(&self.file, values))
    }

    fn covered(&self, command: &str, params: &Value, objects: &[kition_kit::CoveredAsk]) -> Result<Option<kition_kit::CoveredAt>, String> {
        let asks = guard_ids::asks(objects);
        Ok(self.covered_by_object_id(command, params, &asks)?.map(|at| guard_ids::covered(&self.file, objects, at)))
    }

    /// The document's content for agents and the editor's shell ([`inspect::overview`]): its tables
    /// with their fields, views, record counts and first records, and its dashboards.
    fn inspect(&self) -> Result<Value, String> {
        let mut answer = agent_read::overview(&self.file)?;
        answer["canUndo"] = Value::Bool(self.file.can_undo());
        answer["canRedo"] = Value::Bool(self.file.can_redo());
        if let Some(reason) = self.file.read_only() {
            answer["readOnly"] = json!(reason);
        }
        Ok(answer)
    }

    fn summary(&self) -> String {
        inspect::summary(&self.file)
    }

    /// The commands as the catalogue publishes them: an agent's ([`agent_write::COMMANDS`]) in
    /// the form an agent writes, each other command the editor's (closed to agents in
    /// `agent.editorOnly`) as the editor runs it.
    fn commands(&self) -> Vec<KitCommand> {
        let mut commands = self.internal_commands();
        for added in agent_write::NEW_COMMANDS {
            commands.push(command(added, "", None, true));
        }
        for command in &mut commands {
            if !agent_write::offered(&command.id) {
                continue;
            }
            let id = command.id.clone();
            command.title = agent_title(&id).to_owned();
            command.params = None;
            command.schema = agent_write::input_schema(&id);
            command.description = agent_write::describe(&id).unwrap_or_default().into();
            command.output_schema = agent_write::output_schema(&id);
            command.mutates = !matches!(id.as_str(), "file.read" | "record.history" | "attachment.get");
            command.targets = None;
            command.notation_required = acts::REQUIRED_PUBLISHED.contains(&id.as_str());
            command.index_numbers = false;
            command.object_types = agent_write::object_types(&id);
            command.objects = agent_write::objects(&id);
            command.places = match id.as_str() {
                "table.add" => &["title", "name"],
                "file.import" => &["path"],
                _ => &[],
            };
            command.name_params = &[];
        }
        if let Some(exports) = commands.iter_mut().find(|command| command.id == export::EXPORT_COMMAND) {
            exports.schema = Some(export::published_input_schema());
            exports.output_schema = Some(export::published_output_schema(agent::error_spec()));
        }
        // The shared comment commands, with the table's anchor (`comments`).
        commands.extend(kition_kit::comments::commands(&comments::TableAnchors));
        if let Some(undo) = commands.iter_mut().find(|command| command.id == "edit.undo") {
            undo.menu = Some(vec!["Edit".into()]);
            undo.shortcut = Some("Cmd+Z".into());
            undo.enabled = self.can_step(true);
        }
        if let Some(redo) = commands.iter_mut().find(|command| command.id == "edit.redo") {
            redo.menu = Some(vec!["Edit".into()]);
            redo.shortcut = Some("Cmd+Shift+Z".into());
            redo.enabled = self.can_step(false);
        }
        commands
    }

    /// The document's content as a `.ktable` file ([`TableFile::content_bytes`]): no history,
    /// the same bytes while the document does not change.
    fn save(&self, _name: Option<&str>) -> Result<Vec<u8>, String> {
        let bytes = self.file.content_bytes().map_err(error)?;
        self.save_pending.replace(Some((self.history.step, self.file.kdm_state_version())));
        Ok(bytes)
    }

    fn mark_saved(&mut self) {
        let (step, version) = self.save_pending.take().unwrap_or_else(|| (self.history.step, self.file.kdm_state_version()));
        self.history.saved = Some(step);
        self.saved_version = Some(version);
    }

    /// A file read again after an outside write: when it is this document and the session holds
    /// nothing unsaved, what it adds is taken in, outside both undo histories, so this session
    /// keeps its own: its state (it holds the document's content alone), compared with this
    /// KDM state's and written by object id as one `import` change, with its blobs, after which the
    /// session holds what the file holds (saved). A file of another document, or one read while
    /// the session holds an unsaved change, cannot be reconciled: `false`, nothing changed.
    fn reconcile_reread(&mut self, fresh: &Self) -> Result<bool, String> {
        if fresh.file.kdm_state().doc_id() != self.file.kdm_state().doc_id() {
            return Ok(false);
        }
        let ours = self.file.kdm_state_version();
        if ours.includes(&fresh.file.kdm_state_version()) {
            return Ok(true);
        }
        // A file opened from its bytes is on a line of its own: it is reconciled only when the
        // session holds nothing the person did not save.
        if self.dirty() {
            return Ok(false);
        }
        let blobs = fresh.file.all_blobs_section().map_err(error)?;
        if !blobs.is_empty() {
            self.add_blobs(&blobs)?;
        }
        let before = kition_kit::session::state(self.file.kdm_state()).map_err(error)?;
        let after = kition_kit::session::state(fresh.file.kdm_state()).map_err(error)?;
        if before == after {
            return Ok(true);
        }
        let schema = kition_table_file::kdm::schema();
        let version = self.file.kdm_state_version();
        let ((), change) = self
            .file
            .transact_as(&import_origin(), |tx| {
                let failed = |err: kition_kdm::KdmError| kition_table_file::TableFileError::Kdm(err.to_string());
                // A text the file changed is the file's, all of it: written whole, as the file's
                // own characters, not merged into this KDM state's (whose undo would put its own
                // back in among them).
                let mut before = before;
                for (id, object) in &after {
                    let Some(old) = before.get_mut(id) else { continue };
                    for field in ["text", "aiPrompt"] {
                        let (Some(Value::String(now)), Some(Value::String(was))) = (object.get(field), old.get(field)) else { continue };
                        if now == was {
                            continue;
                        }
                        let target = kition_kdm::ObjectId::from_string(id.clone());
                        let len = tx.text_len(&target, field).map_err(failed)?;
                        if len > 0 {
                            tx.text_delete(&target, field, 0, len).map_err(failed)?;
                        }
                        if !now.is_empty() {
                            tx.text_insert(&target, field, 0, now).map_err(failed)?;
                        }
                        if let Some(old) = old.as_object_mut() {
                            old.insert(field.to_owned(), Value::String(now.clone()));
                        }
                    }
                }
                kition_kit::session::write_state(tx, &schema, &before, &after).map_err(|err| kition_table_file::TableFileError::Kdm(err.to_string()))
            })
            .map_err(error)?;
        self.grid.note(&version, &self.file.kdm_state_version(), Some(&change));
        self.revision += 1;
        self.history.left();
        // The session holds what the file holds.
        self.history.saved = Some(self.history.step);
        self.saved_version = Some(self.file.kdm_state_version());
        if change != TableChange::default() {
            let mut value = change_json(&self.doc.document_id.to_string(), &import_origin(), &change);
            value["documentPath"] = Value::from(self.name.clone());
            self.imported.push(value);
        }
        Ok(true)
    }

    /// What is wrong with the document (`check.rs`, catalogued in `agent/checks.json`).
    fn check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        check::check(&self.file)
    }

    /// A file as a new document (`KitTemplates 1.0` TI1): a `.ktable` holds a copy of its KDM
    /// state under a new id (`kition_table_file::identity`, the functions the headless
    /// `file.fork` uses).
    fn fork_file(bytes: &[u8], _format: &str) -> Result<Vec<u8>, String> {
        use kition_table_file::identity::{embedded_kdm_state, replace_kdm_state};
        kition_kit::session::fork_embedded(bytes, kition_table_file::kdm::schema(), embedded_kdm_state, replace_kdm_state)
    }

    /// A template as a new document (TI5): a `.ktable` keeps no times, revision or properties and
    /// Table has no template format, so only its comments change: left out unless the caller
    /// keeps them (`kition_kit::session::instantiate_embedded` with the functions `fork_file` uses).
    fn instantiate_format(
        bytes: &[u8],
        format: &str,
        params: &kition_kit::template::InstantiateFormatParams,
    ) -> Result<kition_kit::template::InstantiatedFormat, kition_kit::template::TemplateError> {
        use kition_table_file::identity::{embedded_kdm_state, replace_kdm_state};
        kition_kit::session::instantiate_embedded(bytes, format, params, kition_table_file::kdm::schema(), embedded_kdm_state, replace_kdm_state)
    }
}

kition_kit::export_kit_document!(TableDocument as "TableDocument");
kition_kit::export_comment_members!(__kition_kit_export::WebDocument as "TableDocument");

/// The comment members (`reconcileComments`, `setCommentRole`, `setCommentName`), exported by
/// `kition_kit::export_comment_members!`.
impl kition_kit::comments::CommentMembers for TableDocument {
    /// Brings the comment threads in line with the comments part `part` the host stored (Kit UI
    /// protocol UI-R8, [`kition_kit::comments::reconciled`]): a `.ktable` holds its comments, so
    /// its part is a mirror and only gives back user ids. One `system` change labelled `comments`,
    /// no undo step; answers the damage.
    fn reconcile_comments(&mut self, part: &kition_kdm::comments_part::KitionComments) -> Result<Value, String> {
        let schema = kition_table_file::kdm::schema();
        let now = kition_kit::session::state(self.file.kdm_state()).map_err(error)?;
        let then = kition_kit::comments::reconciled(&now, &schema, part).map_err(error)?;
        if now == then {
            return Ok(json!({ "kind": "none" }));
        }
        let before = self.file.kdm_state_version();
        let origin = Origin::system("comments");
        let ((), change) = self
            .file
            .transact_as(&origin, |tx| {
                kition_kit::session::write_state(tx, &schema, &now, &then).map_err(|err| kition_table_file::TableFileError::Kdm(err.to_string()))
            })
            .map_err(error)?;
        Ok(self.took(&before, &change, false))
    }

    /// What the person the editor serves may do with comments (KitCommon CM-C12).
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        self.comment_role = role;
    }

    /// The display name of the person the editor serves: a comment whose author is only that name
    /// is theirs (KitCommon CM-C12, `kition_kit::comments::is_own`).
    fn set_comment_name(&mut self, name: &str) {
        self.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }
}

#[cfg(test)]
mod agent_tests;
#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod round_trip_tests;
#[cfg(test)]
mod tests;
