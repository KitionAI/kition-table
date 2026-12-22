//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-table` serves, on the fixtures in
//! `conformance/`: what `kit.json` claims with `level: agent-ready`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use kition_headless::{Headless, KitInfo};
use kition_table_kit::TableDocument;

const MANIFEST: &str = include_str!("../../../kit.json");

/// The commands `kition-table` serves through lent files (its `SANDBOXED`).
const SANDBOXED: &[&str] = &["file.previewImport", "file.runImport", "file.import"];

#[test]
fn passes_the_shared_agent_ready_check() {
    // The previews' faces, as the executable registers them.
    kition_table_fonts::register_embedded();
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let kit = KitInfo::from_manifest(MANIFEST, SANDBOXED, kition_table_kit::EDITOR_STATE).unwrap();
    let backend = || Headless::<TableDocument>::with_kdm_state_port(kit.clone()).with_comment_members();
    if let Err(failures) = kition_headless::agent_ready::check(MANIFEST, repo, backend) {
        panic!("{failures:#?}");
    }
}
