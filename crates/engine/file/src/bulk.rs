//! Bulk record operations addressed by row key.

use kition_kdm::ObjectId;
use kition_time::now_millis;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::json;
use crate::kdm::commit::{by_field_id, field_objects_by_name, table_object};
use crate::kdm::model::{self, Anchor};
use crate::links::dedupe;
use crate::{Result, TableFile, TableFileError};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkDeleteResult {
    pub deleted_count: i64,
    pub missing_keys: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkCopyResult {
    pub copied_count: i64,
    pub new_row_keys: Vec<String>,
}

impl TableFile {
    /// The given row keys that name live records of the table, in the given order.
    fn live_row_keys(&self, table_id: i64, keys: &[String]) -> Vec<String> {
        keys.iter().filter(|key| self.index.live_record_by_key(key).is_some_and(|row| row.table == table_id)).cloned().collect()
    }

    pub fn bulk_delete_records(&mut self, table_id: i64, row_keys: &[String]) -> Result<BulkDeleteResult> {
        self.writable()?;
        if table_id <= 0 {
            return Err(TableFileError::invalid("tableId is required"));
        }
        let cleaned = dedupe(row_keys);
        if cleaned.is_empty() {
            return Ok(BulkDeleteResult::default());
        }
        let existing = self.live_row_keys(table_id, &cleaned);
        let missing_keys: Vec<String> = cleaned.iter().filter(|key| !existing.contains(key)).cloned().collect();
        if existing.is_empty() {
            return Ok(BulkDeleteResult { deleted_count: 0, missing_keys });
        }
        let table = table_object(&self.index, table_id)?;
        let records: Vec<ObjectId> = existing.iter().map(ObjectId::from_string).collect();
        let (deleted, _) = self.commit(|tx| model::delete_records(tx, &table, &records))?;
        Ok(BulkDeleteResult { deleted_count: i64::try_from(deleted).unwrap_or(i64::MAX), missing_keys })
    }

    /// Copies records (in the order given) to `targetPosition`: just before the first record at
    /// that position or later. `targetPosition <= 0` appends.
    pub fn bulk_copy_records(&mut self, table_id: i64, row_keys: &[String], target_position: i64) -> Result<BulkCopyResult> {
        self.writable()?;
        if table_id <= 0 {
            return Err(TableFileError::invalid("tableId is required"));
        }
        let cleaned = dedupe(row_keys);
        if cleaned.is_empty() {
            return Ok(BulkCopyResult::default());
        }
        let ordered = self.live_row_keys(table_id, &cleaned);
        if ordered.is_empty() {
            return Ok(BulkCopyResult::default());
        }
        let table = table_object(&self.index, table_id)?;
        let at = if target_position <= 0 {
            None
        } else {
            self.index.record_at_or_after(table_id, target_position, None).map(|row| Anchor::Before(row.key.clone()))
        };
        let names = field_objects_by_name(&self.index, table_id);
        let rows: Vec<Map<String, Value>> = ordered
            .iter()
            .map(|key| {
                let row = self.index.live_record_by_key(key).filter(|row| row.table == table_id).ok_or(TableFileError::NotFound)?;
                Ok(by_field_id(&names, &json::object(&row.values)))
            })
            .collect::<Result<_>>()?;
        let created_by = self.created_by();
        let (ids, _) = self.commit(|tx| model::create_records(tx, &table, at.as_ref(), &rows, now_millis(), &created_by))?;
        Ok(BulkCopyResult {
            copied_count: i64::try_from(ids.len()).unwrap_or(i64::MAX),
            new_row_keys: ids.into_iter().map(|id| id.to_string()).collect(),
        })
    }
}
