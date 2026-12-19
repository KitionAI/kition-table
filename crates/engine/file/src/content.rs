//! A `.ktable` as a person's file: the document's content, not its history (kition-sdk data model
//! 7.3 and 7.4, KitModel M25).
//!
//! The session keeps everything editing needs: the KDM state with its change log and undo, the
//! origin log and the record history the `record.history` command reads. The file it saves holds
//! none of that ([`TableFile::content_bytes`]): it is the Kition document file
//! ([`crate::container`]) whose `content.json` is the KDM state's content
//! (`KdmState::content_snapshot`: the state and nothing else, no version, no origin, no deleted or
//! overwritten value), so a document saved again unchanged is the same bytes. When the session
//! holds the bytes of attachments the content names (blobs: `attachment.add` without a host), the
//! file is a package carrying them under `assets/<sha256>` (plan D4: an engine with attachment
//! bytes and no host saves a package). The history stays with the host's store (the KDM state's
//! snapshot and its checkpoints), never in the file.
//!
//! A file opens with [`TableFile::open_bytes`]: its KDM state holds the document's id and its
//! objects' ids, on a new line of changes.

use std::collections::BTreeMap;

use kition_kdm::KDM_VERSION;

use crate::blobs::blob_hash_candidates;
use crate::container::{self, Container, Meta};
use crate::{Result, TableFile, TableFileError};

impl TableFile {
    /// The file's bytes as a person's file holds them (see the module documentation). A document
    /// that did not change since saves the same bytes.
    pub fn content_bytes(&self) -> Result<Vec<u8>> {
        let content = self.kdm_state.content_snapshot()?;
        let assets = self.named_blobs(&content)?;
        let meta = Meta {
            kdm: KDM_VERSION,
            schema_version: self.kdm_state.schema().schema_version,
            doc_id: self.kdm_state.doc_id().to_string(),
            ..Meta::default()
        };
        let mut file = Container { meta, content, extra: self.extra.clone() };
        container::pack(&mut file, assets);
        container::write(&file).map_err(|error| TableFileError::invalid(error.to_string()))
    }

    /// The `(hash, bytes)` of every blob the session holds that `content` names.
    fn named_blobs(&self, content: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
        if !self.session.holds_blobs() {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for hash in blob_hash_candidates(content) {
            if let Some(blob) = self.blob(&hash)? {
                found.push((hash, blob.bytes));
            }
        }
        Ok(found)
    }

    /// Takes the attachments a package carried (`(sha256, bytes)`, checked against their names)
    /// into the session's blobs, with the name and MIME type the first attachment value naming
    /// each one gives (by its bytes' signature when none does). Not an edit: no undo step.
    pub(crate) fn take_packed_assets(&mut self, assets: &[(String, Vec<u8>)]) -> Result<()> {
        let mut metadata: BTreeMap<&str, (String, String)> = BTreeMap::new();
        for record in self.index.live_records() {
            let cells: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&record.values)?;
            for item in cells.values().filter_map(|cell| cell.as_array()).flatten() {
                let Some(hash) =
                    item["url"].as_str().and_then(|url| crate::blobs::blob_hash_of_url(url).or_else(|| crate::assets::asset_hash_of_url(url)))
                else {
                    continue;
                };
                let Some((known, _)) = assets.iter().find(|(known, _)| known == hash) else { continue };
                metadata.entry(known.as_str()).or_insert_with(|| {
                    (item["name"].as_str().unwrap_or_default().to_owned(), item["mimeType"].as_str().unwrap_or_default().to_owned())
                });
            }
        }
        for (hash, bytes) in assets {
            let (name, mime) = metadata.get(hash.as_str()).cloned().unwrap_or_default();
            let mime = if mime.is_empty() { crate::blobs::sniff_mime(bytes).to_owned() } else { mime };
            let info = crate::BlobInfo { hash: hash.clone(), mime, name, size: bytes.len() as u64 };
            self.session.put_blob(info, bytes);
        }
        Ok(())
    }
}
