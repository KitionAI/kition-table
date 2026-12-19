//! The template conformance check (`kition_headless::template_ready`, `KitTemplates 1.0` section
//! 12) on Kition Table: its sample templates, instantiated through `template.instantiate` as a
//! host calls it, give documents that follow the rules. A `.ktable` embeds its document's KDM
//! state, so a new table holds a copy under a new id (TI1); its comments are left out unless the
//! caller keeps them (TI5); a `.ktable` whose attachments the host keeps (`kition-asset:<hash>`,
//! no `assets/` entries) comes back as a package holding them (TI3). The engine's own `forkFile`
//! and `instantiateFormat`, the page's steps, are checked on every sample (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use kition_headless::template_ready::{self, Object, Page, Template, TemplateProbe};
use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit::template::{InstantiateFormatParams, TemplateComments};
use kition_kit_server::{ErrorReason, RpcError};
use kition_table_file::container;
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

/// The commands `kition-table` serves through lent files (its `SANDBOXED`).
const SANDBOXED: &[&str] = &["file.previewImport", "file.runImport", "file.import"];

/// Where a `.ktable` keeps its KDM state: what the headless executable gives its backend.
struct TableFiles;

fn unsupported(error: impl std::fmt::Display) -> RpcError {
    RpcError::kit_detail(ErrorReason::UnsupportedFormat, error.to_string())
}

impl EmbeddedKdmState for TableFiles {
    fn schema(&self) -> Arc<kition_kdm::Schema> {
        kition_table_file::kdm::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, RpcError> {
        kition_table_file::identity::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, RpcError> {
        kition_table_file::identity::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}

/// The comments a `.ktable` holds: its KDM state's `Comment` objects.
struct Probe;

impl TemplateProbe for Probe {
    fn comments(&self, file: &[u8], _format: &str) -> Result<usize, String> {
        template_ready::kdm_comments(&TableFiles, file)
    }
}

fn run(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// A table of two records with one comment on the first.
fn commented() -> Vec<u8> {
    let mut doc = TableDocument::create("commented.ktable", 0, 0).unwrap();
    let mut records = Vec::new();
    for title in ["Brief", "Venue"] {
        records.push(run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }))["result"]["id"].as_i64().unwrap());
    }
    let ids = doc.collaboration_ids(&json!({ "tableId": 1, "recordIds": records })).unwrap();
    let record = format!("record:{}", ids["records"][0][1].as_str().unwrap());
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [record] }, "body": "Which venue?", "author": "user:ada", "name": "Ada" }));
    doc.saved_bytes().unwrap()
}

/// A table whose record names an attachment the host keeps: the saved file without its `assets/`
/// entries, and the attachment's object.
fn with_attachments() -> (Vec<u8>, Vec<(String, Object)>) {
    let mut doc = TableDocument::create("files.ktable", 0, 0).unwrap();
    run(&mut doc, "field.add", json!({ "tableId": 1, "name": "files", "title": "Files", "kind": "attachment" }));
    let data = b"an attachment of the template";
    let attachment = run(&mut doc, "attachment.add", json!({ "tableId": 1, "name": "brief.txt", "mimeType": "text/plain", "data": base64_of(data) }))
        ["result"]
        .clone();
    run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "Brief", "files": [attachment] } }));
    let mut parts = container::read(&doc.saved_bytes().unwrap()).unwrap();
    let packed: Vec<String> = parts.extra.iter().filter_map(|(name, _)| name.strip_prefix(container::PACKED).map(str::to_owned)).collect();
    assert_eq!(packed.len(), 1, "the control: the saved table carries its attachment");
    parts.extra.retain(|(name, _)| !name.starts_with(container::PACKED));
    let objects = packed.into_iter().map(|hash| (hash, Object { bytes: data.to_vec(), mime: "text/plain".into() })).collect();
    (container::write(&parts).unwrap(), objects)
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[test]
fn table_instantiates_templates_by_the_rules() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    assert!(manifest["headless"]["features"].as_array().unwrap().iter().any(|feature| feature == "template.instantiate"));
    let (files, objects) = with_attachments();
    let templates = [Template::new("commented.ktable", commented()).comments(1), Template::new("files.ktable", files).objects(objects)];
    let kit = || {
        let info = KitInfo::from_manifest(MANIFEST, SANDBOXED, kition_table_kit::EDITOR_STATE).unwrap();
        Headless::<TableDocument>::with_kdm_state_port(info).with_file_identity(FileIdentity::Embedded(Arc::new(TableFiles)))
    };
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &Probe, Page::of::<TableDocument>(), kit) {
        panic!("{}", failures.join("\n"));
    }
}

/// The engine's own fork (the page's `forkFile`) gives a `.ktable` a new id; its format function
/// leaves the comments out by default and keeps them when asked.
#[test]
fn the_engine_forks_and_drops_comments_as_headless_does() {
    let file = commented();
    let forked = TableDocument::fork_file(&file, "ktable").unwrap();
    let id = |bytes: &[u8]| container::read(bytes).unwrap().meta.doc_id;
    assert_ne!(id(&forked), id(&file));
    let params = InstantiateFormatParams::default();
    let made = TableDocument::instantiate_format(&forked, "ktable", &params).unwrap();
    assert_eq!(made.format, "ktable");
    assert_eq!(template_ready::kdm_comments(&TableFiles, &made.bytes).unwrap(), 0);
    assert_eq!(template_ready::kdm_comments(&TableFiles, &forked).unwrap(), 1);
    assert_eq!(id(&made.bytes), id(&forked), "dropping comments keeps the forked id");
    assert!(TableDocument::open("made.ktable", &made.bytes).is_ok());
    let kept = InstantiateFormatParams { comments: TemplateComments::Keep, ..params };
    assert_eq!(TableDocument::instantiate_format(&forked, "ktable", &kept).unwrap().bytes, forked);
}
