//! The index as a source of derived values ([`DeriveSource`]): the live fields, link targets and
//! linked records' values, from the rows in memory.

use super::Index;
use crate::computed::{DeriveSource, LinkTarget};
use crate::source::Field;
use crate::{Result, json};

impl DeriveSource for Index {
    fn derive_field(&self, field_id: i64) -> Result<Option<Field>> {
        Ok(self.field(field_id).map(|row| row.field.clone()))
    }

    fn link_target(&self, field_id: i64) -> Result<LinkTarget> {
        let Some(row) = self.field(field_id) else {
            return Ok(None);
        };
        let target = json::int_option(&row.field.options, "target_table_id");
        let Some(table) = self.table(target) else {
            return Ok(None);
        };
        let primary =
            table.primary_field.and_then(|id| self.field(id)).filter(|field| field.field.table_id == target).map(|field| field.field.clone());
        Ok(Some((target, primary)))
    }

    fn link_rows(&self, from_table: i64, from_record: i64, field_id: i64, target: i64) -> Result<Vec<(i64, String, String)>> {
        Ok(self
            .links_from(from_record, field_id)
            .filter(|link| link.from_table == from_table && link.to_table == target)
            .filter_map(|link| self.record(link.to))
            .map(|record| (record.id, record.key.to_string(), record.values.clone()))
            .collect())
    }

    /// Always in link order.
    fn linked_values(&self, record: i64, link_field: i64, _ordered: bool) -> Result<Vec<(i64, String)>> {
        Ok(self.links_from(record, link_field).filter_map(|link| self.record(link.to)).map(|record| (record.id, record.values.clone())).collect())
    }
}
