//! What a session holds beside its document and never saves (plan 2026-12-06-table-no-sqlite,
//! section 3): the record history of its writes, the origin log, and the attachment bytes it
//! holds.
//!
//! - Record history: one entry per change a write made to a record (its creation, each stored
//!   cell that changed, its deletion), as the index applied the write
//!   ([`crate::index::Index::apply_with_history`]). `record.history` reads it.
//! - Origin log: the version each write brought the replica to and the write's origin, the newest
//!   [`ORIGIN_LOG_ROWS`] of them, and the version the newest dropped one had reached
//!   ([`crate::kdm::changes`] reads it).
//! - Attachment bytes: content-addressed blobs ([`crate::blobs`]) the session holds, keyed by
//!   their SHA-256. Nothing deletes them (undo may bring back a value that names one).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use kition_kdm::Version;
use kition_time::Millis;
use serde_json::Value;

use crate::blobs::{Blob, BlobInfo};
use crate::history::{HistoryAction, HistoryEntry, parse_payload};
use crate::{Result, TableFileError};

/// One change a write made to a record, as the index applied it: `before` and `after` are the
/// record's values (a creation's stored cells, a deletion's values, derived ones included) or
/// one stored cell's (`field_id`).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordEvent {
    pub table_id: i64,
    pub record_id: i64,
    pub field_id: Option<i64>,
    pub action: HistoryAction,
    pub before: Value,
    pub after: Value,
}

/// See the module documentation.
#[derive(Debug, Clone, Default)]
pub struct Session {
    document_id: String,
    /// Every entry, oldest first: the entry at `n` has id `n + 1`.
    history: Vec<HistoryRow>,
    /// The entries of each `(table, record)`, oldest first.
    by_record: HashMap<(i64, i64), Vec<usize>>,
    /// The origin log, oldest first: `(version reached, encoded origin)`.
    origins: VecDeque<(Version, String)>,
    /// The version of the newest entry the origin log dropped, if it dropped any.
    origin_floor: Option<Version>,
    /// The attachment bytes the session holds, by hash.
    blobs: BTreeMap<String, Arc<Blob>>,
}

/// How many entries the origin log ([`Session::record_origin`]) keeps: the newest ones.
pub const ORIGIN_LOG_ROWS: usize = 1000;

/// An entry as the relational row holds it: values as JSON text.
#[derive(Debug, Clone)]
struct HistoryRow {
    table_id: i64,
    record_id: i64,
    field_id: Option<i64>,
    action: HistoryAction,
    before: String,
    after: String,
    actor: String,
    created_at: Millis,
}

impl Session {
    /// A session of the document `document_id` (the session's `document_id`, which history
    /// entries name).
    pub fn new(document_id: String) -> Self {
        Self { document_id, ..Self::default() }
    }

    /// Appends one write's record changes, made by `actor` at `now`.
    pub fn log(&mut self, events: Vec<RecordEvent>, actor: &str, now: Millis) {
        for event in events {
            self.by_record.entry((event.table_id, event.record_id)).or_default().push(self.history.len());
            self.history.push(HistoryRow {
                table_id: event.table_id,
                record_id: event.record_id,
                field_id: event.field_id,
                action: event.action,
                before: event.before.to_string(),
                after: event.after.to_string(),
                actor: actor.to_owned(),
                created_at: now,
            });
        }
    }

    /// A record's history in this session, newest first; `limit <= 0` answers everything, else
    /// `limit` entries after skipping `offset`. Also answers how many there are.
    pub fn record_history(&self, table_id: i64, record_id: i64, limit: i64, offset: i64) -> Result<(Vec<HistoryEntry>, i64)> {
        if table_id <= 0 || record_id <= 0 {
            return Err(TableFileError::invalid("table_id and record_id are required"));
        }
        let at: &[usize] = self.by_record.get(&(table_id, record_id)).map_or(&[], Vec::as_slice);
        let total = i64::try_from(at.len()).unwrap_or(i64::MAX);
        let newest = at.iter().rev().filter_map(|at| self.history.get(*at).map(|row| self.entry(*at, row)));
        let entries = if limit > 0 {
            let skip = usize::try_from(offset.max(0)).unwrap_or(usize::MAX);
            newest.skip(skip).take(usize::try_from(limit).unwrap_or(usize::MAX)).collect()
        } else {
            newest.collect()
        };
        Ok((entries, total))
    }

    /// Notes in the origin log that a write of `origin` (an encoded [`kition_kdm::Origin`])
    /// brought the replica to `version`. The log keeps the newest [`ORIGIN_LOG_ROWS`] entries;
    /// the version of the newest it drops is kept as its floor.
    pub fn record_origin(&mut self, version: Version, origin: &str) {
        self.origins.push_back((version, origin.to_owned()));
        while self.origins.len() > ORIGIN_LOG_ROWS {
            if let Some((dropped, _)) = self.origins.pop_front() {
                self.origin_floor = Some(dropped);
            }
        }
    }

    /// The origin log's entries, oldest first: `(version, encoded origin)`.
    pub fn origin_log(&self) -> impl Iterator<Item = &(Version, String)> {
        self.origins.iter()
    }

    /// The version of the newest entry the origin log dropped, if it dropped any.
    pub fn origin_log_floor(&self) -> Option<&Version> {
        self.origin_floor.as_ref()
    }

    /// Holds `bytes` as the blob `info.hash` unless it is held already (the first MIME type and
    /// name stay); answers whether it was new.
    pub(crate) fn put_blob(&mut self, info: BlobInfo, bytes: &[u8]) -> bool {
        if self.blobs.contains_key(&info.hash) {
            return false;
        }
        self.blobs.insert(info.hash.clone(), Arc::new(Blob { info, bytes: bytes.to_vec() }));
        true
    }

    /// The blob `hash`, when the session holds it.
    pub(crate) fn blob(&self, hash: &str) -> Option<&Blob> {
        self.blobs.get(hash).map(Arc::as_ref)
    }

    /// The hashes of the blobs the session holds, in order.
    pub(crate) fn blob_hashes(&self) -> impl Iterator<Item = &String> {
        self.blobs.keys()
    }

    /// Whether the session holds any blob.
    pub(crate) fn holds_blobs(&self) -> bool {
        !self.blobs.is_empty()
    }

    /// Every entry of this session, oldest first.
    pub fn history(&self) -> Vec<HistoryEntry> {
        self.history.iter().enumerate().map(|(at, row)| self.entry(at, row)).collect()
    }

    fn entry(&self, at: usize, row: &HistoryRow) -> HistoryEntry {
        HistoryEntry {
            id: i64::try_from(at).map_or(i64::MAX, |at| at + 1),
            document_id: self.document_id.clone(),
            table_id: row.table_id,
            record_id: row.record_id,
            field_id: row.field_id,
            action: row.action.as_str().to_owned(),
            before: parse_payload(&row.before),
            after: parse_payload(&row.after),
            actor: row.actor.clone(),
            created_at: row.created_at,
        }
    }
}
