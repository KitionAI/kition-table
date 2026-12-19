//! The document a `.ktable` file carries (`file.identity` and `file.fork`, Kit Process
//! Protocol section 5.6, KitModel M7a).
//!
//! A `.ktable` is the Kition document file ([`crate::container`]): its `content.json` is its
//! document's KDM content, with the document's id, so a byte copy of a file is the same document.
//! [`embedded_kdm_state`] reads that content without opening the file for editing;
//! [`replace_kdm_state`] writes the file again around another KDM state (the SDK's copy of it under a
//! new docId), keeping none of the source's identity.

use std::collections::BTreeSet;

use kition_kdm::KdmState;

use crate::blobs::blob_hash_candidates;
use crate::container;
use crate::kdm::schema;
use crate::{Result, TableFileError, file};

/// The KDM state `bytes` (a `.ktable` file) embeds, as one KDM snapshot: its content
/// (`content.json`), or `None` for an empty file (one made for the kit before it saved a table
/// there). Refuses, as [`crate::TableFile::open_bytes`] does, bytes that are no table file
/// (`not-a-table`), a damaged one (`damaged`, also a `meta.json` naming another document than its
/// content) and a newer one (`too-new`). Never writes.
pub fn embedded_kdm_state(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let (parts, _) = file::read_file(bytes)?;
    Ok(Some(parts.content))
}

/// `bytes` (a `.ktable` file) holding the document `snapshot` instead of its own (`file.fork`):
/// `content.json` is the snapshot's content and `meta.json`'s docId the snapshot's, so no earlier
/// identity stays in the file. A package keeps the attachments the new content names and no
/// other; entries this build does not know are kept. Refuses bytes that are no table file (as
/// [`embedded_kdm_state`] does) and a snapshot that is no table document.
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    let (mut parts, _) = file::read_file(bytes)?;
    let kdm_state = KdmState::load(schema(), snapshot, crate::ids::actor()).map_err(file::refused_content)?;
    parts.meta.doc_id = kdm_state.doc_id().to_string();
    parts.meta.schema_version = kdm_state.schema().schema_version;
    parts.content = kdm_state.content_snapshot()?;
    let named: BTreeSet<String> = blob_hash_candidates(&parts.content).into_iter().collect();
    parts.extra.retain(|(name, _)| name.strip_prefix(container::PACKED).is_none_or(|hash| named.contains(hash)));
    container::write(&parts).map_err(|error| TableFileError::invalid(error.to_string()))
}

/// `bytes` (a `.ktable` file) without the comment threads and comments its document holds
/// (`KitTemplates 1.0` TI5, a table made from a template with `comments: "drop"`), everything else
/// as it was; unchanged when it holds none, or for an empty file. Refuses what
/// [`embedded_kdm_state`] refuses. A pure function.
pub fn without_comments(bytes: &[u8]) -> Result<Vec<u8>> {
    use kition_kdm::Origin;
    use kition_kdm::comment::{COMMENT_THREAD_TYPE, COMMENT_TYPE};
    let Some(content) = embedded_kdm_state(bytes)? else { return Ok(bytes.to_vec()) };
    let mut kdm_state = KdmState::load(schema(), &content, crate::ids::actor()).map_err(file::refused_content)?;
    let comments = kdm_state.objects_of_type(COMMENT_TYPE);
    let threads = kdm_state.objects_of_type(COMMENT_THREAD_TYPE);
    if comments.is_empty() && threads.is_empty() {
        return Ok(bytes.to_vec());
    }
    kdm_state.transact(&Origin::system("template"), |tx| {
        for id in comments.iter().chain(&threads) {
            if tx.exists(id) {
                tx.delete(id)?;
            }
        }
        Ok(())
    })?;
    replace_kdm_state(bytes, &kdm_state.content_snapshot()?)
}
