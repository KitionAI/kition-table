//! `addFont` (the picture's faces), `createBlankDocument` (a person's New table), and the extras
//! on the exported `TableDocument` class, reached with `KitEngine.invoke(name, …)`: `call` (one data-document request), `takeImported`, `gridOpen`, `gridSync` and `gridStats`
//! (the editor's arrangement, `grid.rs`), and engine contract 2's KDM state members
//! (`openWithKdmState`, `snapshot`, `undo`, `redo`, the object model's `modelDescribe` and
//! `modelBatch`, a draft's `mergeChanges` and `compareChanges`, `restoreState`, `changesSince`,
//! `modelReply`, `reconcileComments`, `setCommentRole` and the rest) in the shapes kition-sdk's `session::web` gives them: the table's
//! KDM state lives in its file, not in a `KitSession`, so they are added by hand.

use kition_kit::wasm_bindgen::prelude::*;

use crate::__kition_kit_export::WebDocument;

fn error(message: String) -> JsError {
    JsError::new(&message)
}

/// An origin in the KDM's commit form, the JSON array `[kind, principal, label]`.
fn origin_of(origin: &str) -> Result<kition_kdm::Origin, JsError> {
    kition_kdm::Origin::decode(origin).ok_or_else(|| error(format!("origin is not [kind, principal, label]: {origin}")))
}

/// Registers a font file for the document's picture and grid (Kition platform E9; kit-editor
/// calls it for Inter, its `fonts`, before a table opens, and for the others, its `lazyFonts`,
/// once `wantsFonts` answers `true`); answers its family name. Without fonts the picture has no
/// text. Text laid out after it is set in the new face.
#[wasm_bindgen(js_name = addFont, wasm_bindgen = kition_kit::wasm_bindgen)]
pub fn add_font(bytes: Vec<u8>) -> Result<String, JsError> {
    kition_table_fonts::add_font(bytes).map_err(error)
}

/// Whether text laid out since the last call had a character none of the registered faces covers
/// (it drew as tofu), or an emoji without the emoji face (Kition platform E9a); the call clears it.
#[wasm_bindgen(js_name = wantsFonts, wasm_bindgen = kition_kit::wasm_bindgen)]
pub fn wants_fonts() -> bool {
    kition_table_fonts::take_wanted()
}

/// The blank document a person starts (a host's New table), as a `TableDocument`: the starter
/// table that `TableDocument.create` makes, with 10 empty records to type into and none of its
/// fields required (`TableDocument::create_blank`). `TableDocument.create` itself makes the
/// starter table alone, for agents and scripts. Takes `create`'s arguments.
#[wasm_bindgen(js_name = createBlankDocument, wasm_bindgen = kition_kit::wasm_bindgen)]
pub fn create_blank_document(name: &str, _width: u32, _height: u32) -> Result<WebDocument, JsError> {
    crate::TableDocument::create_blank(name).map(WebDocument).map_err(error)
}

#[wasm_bindgen(js_class = "TableDocument", wasm_bindgen = kition_kit::wasm_bindgen)]
impl WebDocument {
    /// One `kition-table-api` request: `params` is JSON (an object, or empty for none); answers
    /// `{ "result", "change" }` as JSON.
    pub fn call(&mut self, method: &str, params: &str) -> Result<String, JsError> {
        let params = kition_kit::parse_params(params).map_err(error)?;
        self.0.call(method, &params).map(|value| value.to_string()).map_err(error)
    }

    /// Runs a command as `origin` (the KDM's commit form, the JSON array `[kind, principal,
    /// label]`): the editor's worker runs an agent's step this way, so the step is the agent's and
    /// the agent's undo (KitModel M12a) takes it back.
    #[wasm_bindgen(js_name = executeAs)]
    pub fn execute_as(&mut self, command: &str, params: &str, origin: &str) -> Result<String, JsError> {
        let params = kition_kit::parse_params(params).map_err(error)?;
        let origin = kition_kdm::Origin::decode(origin).ok_or_else(|| error(format!("origin is not [kind, principal, label]: {origin}")))?;
        self.0.execute_as(command, params, &origin).map(|value| value.to_string()).map_err(error)
    }

    /// The `TableChange`s of the KDM state changes imported since the last call, as a JSON array
    /// of `table/changed` params.
    #[wasm_bindgen(js_name = takeImported)]
    pub fn take_imported(&mut self) -> String {
        serde_json::Value::Array(self.0.take_imported()).to_string()
    }

    /// Arranges a view for the editor: `params` is JSON `{tableId, viewId?, config?, query?,
    /// collapsed?}`; answers the axis (`kition-table-arrange`, format v2) as bytes.
    #[wasm_bindgen(js_name = gridOpen)]
    pub fn grid_open(&mut self, params: &str) -> Result<Vec<u8>, JsError> {
        let params = kition_kit::parse_params(params).map_err(error)?;
        self.0.grid_open(&params).map_err(error)
    }

    /// The editor's arrangement brought to the document's current state: the new axis, or no
    /// bytes when the axis is the same.
    #[wasm_bindgen(js_name = gridSync)]
    pub fn grid_sync(&mut self) -> Result<Vec<u8>, JsError> {
        self.0.grid_sync().map_err(error)
    }

    /// Which cells of a run of the arrangement's rows hold the search: `params` is JSON `{epoch,
    /// from, count, fieldIds}`; answers the hits (`kition-table-arrange`, hits format v1) as bytes.
    #[wasm_bindgen(js_name = gridHits)]
    pub fn grid_hits(&mut self, params: &str) -> Result<Vec<u8>, JsError> {
        let params = kition_kit::parse_params(params).map_err(error)?;
        self.0.grid_hits(&params).map_err(error)
    }

    /// How long arranging took, as JSON (for performance tests).
    #[wasm_bindgen(js_name = gridStats)]
    pub fn grid_stats(&self) -> String {
        self.0.grid_stats().to_string()
    }

    pub fn version(&mut self) -> Vec<u8> {
        self.0.version()
    }

    #[wasm_bindgen(js_name = exportChanges)]
    pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.export_changes(since).map_err(error)
    }

    #[wasm_bindgen(js_name = importChanges)]
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<String, JsError> {
        self.0.import_changes(bytes).map(|damage| damage.to_string()).map_err(error)
    }

    /// Every blob (an attachment held in the file) the document holds, for a peer's `addBlobs`.
    pub fn blobs(&mut self) -> Result<Vec<u8>, JsError> {
        self.0.blobs().map_err(error)
    }

    /// The blobs the changes since `since` name, encoded like `blobs()`: for live sync, so a
    /// change ships only the blobs it needs.
    #[wasm_bindgen(js_name = blobsSince)]
    pub fn blobs_since(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
        self.0.blobs_since(since).map_err(error)
    }

    /// Stores a peer's blobs (from their `blobs()` or `blobsSince`) before their changes import.
    #[wasm_bindgen(js_name = addBlobs)]
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), JsError> {
        self.0.add_blobs(bytes).map(|_| ()).map_err(error)
    }

    /// The KDM state as a snapshot, for a peer's `openWithKdmState` (engine contract 2).
    pub fn snapshot(&mut self) -> Result<Vec<u8>, JsError> {
        self.0.snapshot().map_err(error)
    }

    /// Undoes the person's last step; answers `{"done", "damage"}` as JSON.
    pub fn undo(&mut self) -> Result<String, JsError> {
        self.0.undo().map(|(done, damage)| serde_json::json!({ "done": done, "damage": damage }).to_string()).map_err(error)
    }

    /// Redoes the person's last undone step; answers `{"done", "damage"}` as JSON.
    pub fn redo(&mut self) -> Result<String, JsError> {
        self.0.redo().map(|(done, damage)| serde_json::json!({ "done": done, "damage": damage }).to_string()).map_err(error)
    }

    /// Opens file bytes with the KDM state a host stored for them (engine contract 2): a snapshot of
    /// the file's own document (a co-editing room's) is merged into it, and empty `bytes` (no file
    /// yet) open the KDM state alone. `fileUnchanged`: the file is as it was when the KDM state was
    /// stored, so the KDM state's comments (a commenter's among them) stay.
    #[wasm_bindgen(js_name = openWithKdmState)]
    pub fn open_with_kdm_state(
        name: &str,
        bytes: &[u8],
        snapshot: &[u8],
        blobs: &[u8],
        file_unchanged: Option<bool>,
    ) -> Result<WebDocument, JsError> {
        crate::TableDocument::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, file_unchanged == Some(true)).map(Self).map_err(error)
    }

    #[wasm_bindgen(js_name = canUndo)]
    pub fn can_undo(&self) -> bool {
        self.0.can_undo()
    }

    #[wasm_bindgen(js_name = canRedo)]
    pub fn can_redo(&self) -> bool {
        self.0.can_redo()
    }

    /// `model/describe` as JSON text.
    #[wasm_bindgen(js_name = modelDescribe)]
    pub fn model_describe(&mut self) -> Result<String, JsError> {
        self.0.model_describe().map(|answer| answer.to_string()).map_err(error)
    }

    /// `model/batch`: the request and the answer as JSON text; a failure's message is the error's
    /// JSON (`{"code", "index", "message"}`).
    #[wasm_bindgen(js_name = modelBatch)]
    pub fn model_batch(&mut self, request: &str) -> Result<String, JsError> {
        let request: serde_json::Value = serde_json::from_str(request).map_err(|err| {
            error(serde_json::json!({ "code": "invalid-op", "index": null, "message": format!("the batch is not JSON: {err}") }).to_string())
        })?;
        self.0.model_batch(&request).map(|answer| answer.to_string()).map_err(error)
    }

    /// A draft's changes taken in as one step of the person's undo, recorded as `origin` (`[kind,
    /// principal, label]`): `{"damage", "summary"}` as JSON.
    #[wasm_bindgen(js_name = mergeChanges)]
    pub fn merge_changes(&mut self, changes: &[u8], origin: &str) -> Result<String, JsError> {
        let origin = origin_of(origin)?;
        self.0.merge_changes(changes, &origin).map(|answer| answer.to_string()).map_err(error)
    }

    /// What merging a draft's changes would change now, as `StateDiff` JSON; nothing changes.
    #[wasm_bindgen(js_name = compareChanges)]
    pub fn compare_changes(&self, changes: &[u8]) -> Result<String, JsError> {
        self.0.compare_changes(changes).map(|answer| answer.to_string()).map_err(error)
    }

    /// Writes the state `snapshot` holds over the document as one change of `origin`; answers
    /// the damage JSON.
    #[wasm_bindgen(js_name = restoreState)]
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &str) -> Result<String, JsError> {
        let origin = origin_of(origin)?;
        self.0.restore_state(snapshot, &origin).map(|damage| damage.to_string()).map_err(error)
    }

    /// The comments part the host stored, brought into the document once it opened (UI-R8);
    /// answers the damage JSON.
    #[wasm_bindgen(js_name = reconcileComments)]
    pub fn reconcile_comments(&mut self, part: &str) -> Result<String, JsError> {
        self.0.reconcile_comments(part).map(|damage| damage.to_string()).map_err(error)
    }

    /// The person's comment role, `edit`, `comment` or `view` (KitCommon CM-C12).
    #[wasm_bindgen(js_name = setCommentRole)]
    pub fn set_comment_role(&mut self, role: &str) -> Result<(), JsError> {
        self.0.set_comment_role(role).map_err(error)
    }

    /// What changed since the version `since` (a receipt) as JSON.
    #[wasm_bindgen(js_name = changesSince)]
    pub fn changes_since(&self, since: &[u8]) -> String {
        self.0.receipt_since(since).to_string()
    }

    /// An agent's reply (JSON text) with its object ids as tool ids.
    #[wasm_bindgen(js_name = modelReply)]
    pub fn model_reply(&self, value: &str) -> Result<String, JsError> {
        let value: serde_json::Value = serde_json::from_str(value).map_err(|err| error(format!("the reply is not JSON: {err}")))?;
        Ok(self.0.model_reply(&value).to_string())
    }

    /// Persistent identities for leases and presence, and projection addresses for peer marks.
    #[wasm_bindgen(js_name = collaborationIds)]
    pub fn collaboration_ids(&self, request: &str) -> Result<String, JsError> {
        let request = kition_kit::parse_params(request).map_err(error)?;
        self.0.collaboration_ids(&request).map(|answer| answer.to_string()).map_err(error)
    }

    /// The file holds its KDM state: there always is one.
    #[wasm_bindgen(getter, js_name = hasKdmState)]
    pub fn has_kdm_state(&self) -> bool {
        true
    }

    #[wasm_bindgen(getter, js_name = docId)]
    pub fn doc_id(&self) -> String {
        self.0.doc_id()
    }
}

/// Every method `call` answers, with the Kition runtime route it mirrors (relative to
/// `/v1/data-documents/{documentId}`), as a JSON array of `[method, route]`: what a host needs to
/// answer Kition's data-document HTTP API from the engine.
#[wasm_bindgen(js_name = tableMethods, wasm_bindgen = kition_kit::wasm_bindgen)]
pub fn table_methods() -> String {
    crate::methods_json()
}
