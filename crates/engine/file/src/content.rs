//! A `.ktable` as a person's file: the document's content, not its history (kition-sdk data model
//! 7.3 and 7.4, KitModel M25).
//!
//! The session keeps everything editing needs: the replica with its change log and undo, the
//! origin log and the record history the `record.history` command reads. The file it saves holds
//! none of that ([`TableFile::content_bytes`]): it is the Kition document file
//! ([`crate::container`]) whose `content.json` is the replica's content
//! (`Replica::content_snapshot`: the state and nothing else, no version, no origin, no deleted or
//! overwritten value), so a document saved again unchanged is the same bytes. When the session
//! holds the bytes of attachments the content names (blobs: `attachment.add` without a host), the
//! file is a package carrying them under `assets/<sha256>` (plan D4: an engine with attachment
//! bytes and no host saves a package). The history stays with the host's store (the replica's
//! snapshot and its checkpoints), never in the file.
//!
//! A file opens with [`TableFile::open_bytes`]: its replica holds the document's id and its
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
        let content = self.replica.content_snapshot()?;
        let assets = self.named_blobs(&content)?;
        let meta = Meta {
            kdm: KDM_VERSION,
            schema_version: self.replica.schema().schema_version,
            doc_id: self.replica.doc_id().to_string(),
            ..Meta::default()
        };
        let mut file = Container { meta, content, extra: self.extra.clone() };
        container::pack(&mut file, assets);
        container::write(&file).map_err(|error| TableFileError::invalid(error.to_string()))
    }

    /// The `(hash, bytes)` of every blob the session holds that `content` names.
    fn named_blobs(&self, content: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
        if !self.has_blob_table()? {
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
    pub(crate) fn take_packed_assets(&self, assets: &[(String, Vec<u8>)]) -> Result<()> {
        let mut metadata: BTreeMap<&str, (String, String)> = BTreeMap::new();
        {
            let mut records = self.conn.prepare("SELECT values_json FROM kition_records WHERE deleted_at IS NULL ORDER BY id")?;
            let mut rows = records.query([])?;
            while let Some(row) = rows.next()? {
                let json = row.get_ref(0)?.as_bytes().map_err(|error| TableFileError::invalid(error.to_string()))?;
                let cells: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(json)?;
                for item in cells.values().filter_map(|cell| cell.as_array()).flatten() {
                    let Some(hash) = item["url"].as_str().and_then(crate::blobs::blob_hash_of_url) else { continue };
                    let Some((known, _)) = assets.iter().find(|(known, _)| known == hash) else { continue };
                    metadata.entry(known.as_str()).or_insert_with(|| {
                        (item["name"].as_str().unwrap_or_default().to_owned(), item["mimeType"].as_str().unwrap_or_default().to_owned())
                    });
                }
            }
        }
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(crate::blobs::CREATE_TABLE)?;
        let now = kition_time::now_millis();
        for (hash, bytes) in assets {
            let (name, mime) = metadata.get(hash.as_str()).cloned().unwrap_or_default();
            let mime = if mime.is_empty() { crate::blobs::sniff_mime(bytes).to_owned() } else { mime };
            tx.execute(
                "INSERT OR IGNORE INTO kition_blobs (hash, mime, name, size, bytes, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![hash, mime, name, bytes.len() as i64, bytes, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
