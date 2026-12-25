//! `kition-table`: the Table kit served headless over the Kit Protocol by `kition-headless`, as the
//! kit's `kit.json` declares it: the same document the in-page editor runs (`kition-table-kit`,
//! Kition's table engine), with the object model (`model.describe`, `model.batch`) over the
//! document's own KDM state, and the identity a file carries (`file.identity`, `file.fork`:
//! a `.ktable` embeds its document's content, [`TableFiles`]). Kition's agent edits tables through Kition's
//! runtime instead; this executable is for other hosts, scripts, and the conformance suite.

use std::sync::Arc;

use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit_server::{ErrorReason, RpcError};

/// Commands whose I/O is in memory or through lent files: `file.runImport`'s `target` is a table, and
/// its bytes come in the params; `file.import` (an agent's one way to import, decision P4) reads the
/// file its `path` names through the files the host lends.
const SANDBOXED: &[&str] = &["file.previewImport", "file.runImport", "file.import"];

/// Where a `.ktable` file keeps the table document's KDM state (`file.identity` and
/// `file.fork`, Kit Process Protocol section 5.6): its `content.json`, the document's content. A
/// fork's file is the source's file around the new document's content, with the attachments a
/// package carries that the content names, and none of the source's identity
/// (`kition_table_file::identity::replace_kdm_state`).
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

fn main() -> std::process::ExitCode {
    // The picture's faces (renders and `file.render`) are files the kit brings: read once text needs
    // one, never compiled in. Never the machine's own fonts.
    kition_table_fonts::fonts_from_package();
    let kit = KitInfo::from_manifest(include_str!("../../../kit.json"), SANDBOXED, kition_table_kit::EDITOR_STATE)
        .and_then(|kit| kit.with_resources(include_str!("../../../resources.lock.json")));
    let kit = match kit {
        Ok(kit) => kit,
        Err(error) => {
            eprintln!("kit: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let backend = Headless::<kition_table_kit::TableDocument>::with_kdm_state_port(kit.clone())
        .with_comment_members()
        .with_file_identity(FileIdentity::Embedded(Arc::new(TableFiles)));
    kition_headless::serve_backend(&kit, backend)
}
