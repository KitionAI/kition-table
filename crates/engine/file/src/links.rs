//! `linkToRecord` fields: links between records and link candidates.

use kition_kdm::ObjectId;
use serde::Serialize;
use serde_json::Value;

use crate::json;
use crate::kdm::commit::{field_object, record_object};
use crate::kdm::model;
use crate::source::Field;
use crate::{Result, TableFile, TableFileError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRef {
    pub row_key: String,
    pub display: String,
}

/// Trimmed, non-empty, first occurrence only.
pub(crate) fn dedupe(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// A record's display text: its value of the primary field.
pub(crate) fn display(values_json: &str, primary: Option<&Field>) -> String {
    let Some(primary) = primary else {
        return String::new();
    };
    match json::object(values_json).get(&primary.name) {
        None | Some(Value::Null) => String::new(),
        Some(value) => json::to_text(value),
    }
}

impl TableFile {
    pub fn list_record_links(&self, from_table_id: i64, from_record_id: i64, field_id: i64) -> Result<Vec<LinkRef>> {
        self.index.read_record_links(from_table_id, from_record_id, field_id)
    }

    /// Replaces the field's links from one record with `targetRowKeys`. Links already there
    /// keep their place; new ones follow, in the given order. Answers the links in link order.
    pub fn replace_record_links(
        &mut self,
        from_table_id: i64,
        from_record_id: i64,
        field_id: i64,
        target_row_keys: &[String],
    ) -> Result<Vec<LinkRef>> {
        self.writable()?;
        let field = self.get_field(from_table_id, field_id).map_err(|err| TableFileError::invalid(format!("field not found: {err}")))?;
        if field.field_type != "linkToRecord" {
            return Err(TableFileError::invalid(format!("field {} is not linkToRecord", field.name)));
        }
        let (target_table_id, primary) = self.resolve_link_target(field_id)?;
        let cleaned = dedupe(target_row_keys);
        let allow_multiple = field.options.get("allowMultiple").and_then(Value::as_bool).unwrap_or(true);
        if !allow_multiple && cleaned.len() > 1 {
            return Err(TableFileError::invalid("field does not allow multiple link targets"));
        }

        let mut targets = Vec::with_capacity(cleaned.len());
        for key in &cleaned {
            if !self.index.live_record_by_key(key).is_some_and(|row| row.table == target_table_id) {
                return Err(TableFileError::invalid(format!("link target not found: {key}")));
            }
            targets.push(ObjectId::from_string(key.clone()));
        }
        let from = record_object(&self.index, from_table_id, from_record_id)?;
        let field_object = field_object(&self.index, from_table_id, field_id)?;
        self.commit(|tx| model::replace_links(tx, &from, &field_object, &targets))?;
        if cleaned.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.index.link_refs(from_table_id, from_record_id, field_id, target_table_id, primary.as_ref()))
    }

    pub fn delete_record_links(&mut self, from_table_id: i64, from_record_id: i64, field_id: i64, target_row_keys: &[String]) -> Result<()> {
        self.writable()?;
        let cleaned = dedupe(target_row_keys);
        if cleaned.is_empty() {
            return Ok(());
        }
        let current = self.index.linked_keys(from_table_id, from_record_id, field_id);
        let kept: Vec<ObjectId> = current.iter().filter(|key| !cleaned.contains(key)).map(|key| ObjectId::from_string(key.clone())).collect();
        if kept.len() == current.len() {
            return Ok(());
        }
        let from = record_object(&self.index, from_table_id, from_record_id)?;
        let field_object = field_object(&self.index, from_table_id, field_id)?;
        self.commit(|tx| model::replace_links(tx, &from, &field_object, &kept))?;
        Ok(())
    }

    /// Records of the link target table whose display text contains `query`
    /// (case-insensitive). `limit` outside 1..=100 means 25.
    pub fn list_link_candidates(&self, field_id: i64, query: &str, limit: i64) -> Result<Vec<LinkRef>> {
        let (target_table_id, primary) = self.resolve_link_target(field_id)?;
        let limit = if limit <= 0 || limit > 100 { 25 } else { limit };
        let limit = usize::try_from(limit).unwrap_or(25);
        let needle = query.trim().to_lowercase();
        let mut out = Vec::new();
        for row in self.index.records(target_table_id) {
            if out.len() >= limit {
                break;
            }
            let text = display(&row.values, primary.as_ref());
            if !needle.is_empty() && !text.to_lowercase().contains(&needle) {
                continue;
            }
            out.push(LinkRef { row_key: row.key.to_string(), display: text });
        }
        Ok(out)
    }

    /// The link field's target table and that table's primary field.
    pub(crate) fn resolve_link_target(&self, field_id: i64) -> Result<(i64, Option<Field>)> {
        self.index.link_target_of(field_id)
    }
}
