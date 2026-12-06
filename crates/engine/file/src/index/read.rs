//! What a [`crate::TableFile`] reads, answered by the index (plan 2026-12-06-table-no-sqlite,
//! stage 7): the API's tables, fields, views, records, column layouts and links, exactly as the
//! relational projection's queries answered them.
//!
//! - Order: tables, fields, views and records by their position, then their id (`ORDER BY
//!   position ASC, id ASC`); column layouts by their position, then the field's id; links by their
//!   id, which is their order.
//! - Only live rows answer; one that is not is [`TableFileError::NotFound`] (`sql: no rows in result
//!   set`), and the link reads keep the projection's messages.
//! - A record's values are its JSON text parsed whole; a read of some fields answers, for each one,
//!   the value the record holds under its name (`null` included) and leaves out the ones it holds
//!   none of ([`Index::record_cells`]).

use serde_json::{Map, Value};

use super::Index;
use super::rows::{RecordRow, TableRow, ViewRow};
use crate::index::Cell;
use crate::links::{LinkRef, display};
use crate::source::{Field, Record, Table, View};
use crate::view_config::ViewField;
use crate::{Result, TableFileError, json};

/// The width a column has when its view holds nothing for it.
const DEFAULT_WIDTH: i64 = 180;

impl Index {
    fn table_api(&self, row: &TableRow) -> Table {
        Table {
            id: row.id,
            document_id: self.document_id.clone(),
            name: row.name.clone(),
            title: row.title.clone(),
            description: row.description.clone(),
            order: row.position,
            primary_field_id: row.primary_field,
            meta: json::object(&row.meta_json),
            fields: self.read_fields(row.id),
            views: self.read_views(row.id),
            created_at: row.times.created_at,
            updated_at: row.times.updated_at,
        }
    }

    fn field_api(&self, field: &Field) -> Field {
        Field { document_id: self.document_id.clone(), ..field.clone() }
    }

    fn view_api(&self, row: &ViewRow) -> View {
        View {
            id: row.id,
            document_id: self.document_id.clone(),
            table_id: row.table,
            title: row.title.clone(),
            view_type: row.view_type.clone(),
            order: row.position,
            locked: row.locked,
            config: json::object(self.view_state.get(&row.id).map_or("{}", |state| state.config.as_str())),
            created_at: row.times.created_at,
            updated_at: row.times.updated_at,
        }
    }

    fn record_api(&self, row: &RecordRow, values: Map<String, Value>) -> Record {
        Record {
            id: row.id,
            document_id: self.document_id.clone(),
            table_id: row.table,
            row_key: row.key.to_string(),
            order: row.position,
            values,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }

    /// The live tables in order, each with its fields and views.
    pub fn read_tables(&self) -> Vec<Table> {
        self.tables().map(|row| self.table_api(row)).collect()
    }

    /// A live table with its fields and views.
    pub fn read_table(&self, table_id: i64) -> Result<Table> {
        self.table(table_id).map(|row| self.table_api(row)).ok_or(TableFileError::NotFound)
    }

    /// A live table's live fields in order; none for a table that is not live.
    pub fn read_fields(&self, table_id: i64) -> Vec<Field> {
        self.fields(table_id).map(|row| self.field_api(&row.field)).collect()
    }

    /// A live field of a table.
    pub fn read_field(&self, table_id: i64, field_id: i64) -> Result<Field> {
        self.field(field_id).filter(|row| row.field.table_id == table_id).map(|row| self.field_api(&row.field)).ok_or(TableFileError::NotFound)
    }

    /// A live field of any table.
    pub fn read_field_by_id(&self, field_id: i64) -> Result<Field> {
        self.field(field_id).map(|row| self.field_api(&row.field)).ok_or(TableFileError::NotFound)
    }

    /// A live table's live views in order.
    pub fn read_views(&self, table_id: i64) -> Vec<View> {
        self.views(table_id).map(|row| self.view_api(row)).collect()
    }

    /// A live view of a table.
    pub fn read_view(&self, table_id: i64, view_id: i64) -> Result<View> {
        self.view(view_id).filter(|row| row.table == table_id).map(|row| self.view_api(row)).ok_or(TableFileError::NotFound)
    }

    /// A live view's table and its configuration, with fields by name and id.
    pub fn read_view_config(&self, view_id: i64) -> Result<(i64, Map<String, Value>)> {
        let view = self.view(view_id).ok_or(TableFileError::NotFound)?;
        Ok((view.table, json::object(self.view_state.get(&view_id).map_or("{}", |state| state.config.as_str()))))
    }

    /// A live view's column layouts, by position then field id: one for every field its
    /// configuration ever gave a width, a visibility or a place to (deleted fields' too).
    pub fn read_view_fields(&self, view_id: i64) -> Result<Vec<ViewField>> {
        if self.view(view_id).is_none() {
            return Err(TableFileError::NotFound);
        }
        let mut fields: Vec<ViewField> = self
            .view_state
            .get(&view_id)
            .map(|state| {
                state
                    .layout
                    .iter()
                    .map(|(field_id, (visible, width, position, frozen))| ViewField {
                        view_id,
                        field_id: *field_id,
                        visible: *visible,
                        width: *width,
                        position: *position,
                        frozen: *frozen,
                    })
                    .collect()
            })
            .unwrap_or_default();
        fields.sort_by_key(|field| (field.position, field.field_id));
        Ok(fields)
    }

    /// One column's layout in a view: `(visible, width, position, frozen)`, the defaults (shown,
    /// [`DEFAULT_WIDTH`] wide, unplaced) when the view holds nothing for it.
    pub fn read_view_field(&self, view_id: i64, field_id: i64) -> (bool, i64, i64, bool) {
        self.view_state.get(&view_id).and_then(|state| state.layout.get(&field_id)).copied().unwrap_or((true, DEFAULT_WIDTH, 0, false))
    }

    /// A live record of a table, whole.
    pub fn read_record(&self, table_id: i64, record_id: i64) -> Result<Record> {
        self.record(record_id)
            .filter(|row| row.table == table_id)
            .map(|row| self.record_api(row, json::object(&row.values)))
            .ok_or(TableFileError::NotFound)
    }

    /// A live record of any table, by its row key.
    pub fn live_record_by_key(&self, row_key: &str) -> Option<&RecordRow> {
        self.record_ids.id(&kition_kdm::ObjectId::from_string(row_key.to_owned())).and_then(|id| self.record(id))
    }

    /// The live records of a table in order, whole; with `limit > 0`, up to `limit` of those whose
    /// position is greater than `offset` (keyset pagination on position).
    pub fn read_records_page(&self, table_id: i64, limit: i64, offset: i64) -> Vec<Record> {
        let rows = self.records(table_id);
        if limit > 0 {
            let offset = offset.max(0);
            let limit = usize::try_from(limit).unwrap_or(usize::MAX);
            rows.filter(|row| row.position > offset).take(limit).map(|row| self.record_api(row, json::object(&row.values))).collect()
        } else {
            rows.map(|row| self.record_api(row, json::object(&row.values))).collect()
        }
    }

    /// How many live records a table has.
    pub fn count_records(&self, table_id: i64) -> i64 {
        i64::try_from(self.records(table_id).count()).unwrap_or(i64::MAX)
    }

    /// The live records of a table that `keep` takes (see [`Index::record_cells`]), in order, each
    /// holding only the values of the fields `names` it has, and their cells' sort keys, by name.
    pub fn read_record_cells(&self, table_id: i64, names: &[String], keep: Option<&mut dyn FnMut(&str) -> bool>) -> Vec<(Record, Vec<Cell>)> {
        self.record_cells(table_id, names, keep)
            .into_iter()
            .map(|(row, cells)| {
                let mut values = Map::new();
                for (name, cell) in names.iter().zip(&cells) {
                    if let Some(value) = &cell.value {
                        values.insert(name.clone(), value.clone());
                    }
                }
                (self.record_api(row, values), cells)
            })
            .collect()
    }

    /// The live records of a table among `row_keys`, whole, in order (by position, then id); a key
    /// of no live record of the table is left out, and a key given twice answers twice.
    pub fn read_records_by_row_keys(&self, table_id: i64, row_keys: &[String]) -> Vec<Record> {
        let mut records: Vec<Record> = row_keys
            .iter()
            .filter_map(|key| self.live_record_by_key(key))
            .filter(|row| row.table == table_id)
            .map(|row| self.record_api(row, json::object(&row.values)))
            .collect();
        records.sort_by_key(|record| (record.order, record.id));
        records
    }

    /// The first live record of a table, in order, whose position is `position` or later and that
    /// is not `except`.
    pub fn record_at_or_after(&self, table_id: i64, position: i64, except: Option<i64>) -> Option<&RecordRow> {
        self.records(table_id).find(|row| row.position >= position && Some(row.id) != except)
    }

    /// A link field's target table and that table's primary field (a live field of it, when the
    /// table names one), as the relational projection resolved them: a field that is not live,
    /// one without a target table, and a target table that is not live are
    /// [`TableFileError::Invalid`].
    pub fn link_target_of(&self, field_id: i64) -> Result<(i64, Option<Field>)> {
        let row = self.field(field_id).ok_or_else(|| TableFileError::invalid(format!("link field not found: {}", TableFileError::NotFound)))?;
        let target = json::int_option(&row.field.options, "target_table_id");
        if target == 0 {
            return Err(TableFileError::invalid("link field is missing target_table_id"));
        }
        let table =
            self.table(target).ok_or_else(|| TableFileError::invalid(format!("link target table not found: {}", TableFileError::NotFound)))?;
        let primary = table.primary_field.and_then(|id| self.read_field(target, id).ok());
        Ok((target, primary))
    }

    /// `(id, row_key, values)` of the live records one record links to through `field_id` in the
    /// `target` table, in link order.
    pub(crate) fn linked_rows(&self, from_table: i64, from_record: i64, field_id: i64, target: i64) -> Vec<&RecordRow> {
        self.links_from(from_record, field_id)
            .filter(|link| link.from_table == from_table && link.to_table == target)
            .filter_map(|link| self.record(link.to))
            .collect()
    }

    /// The records one record links to through a link field, with their display text, in link
    /// order.
    pub fn read_record_links(&self, from_table: i64, from_record: i64, field_id: i64) -> Result<Vec<LinkRef>> {
        let (target, primary) = self.link_target_of(field_id)?;
        Ok(self.link_refs(from_table, from_record, field_id, target, primary.as_ref()))
    }

    pub(crate) fn link_refs(&self, from_table: i64, from_record: i64, field_id: i64, target: i64, primary: Option<&Field>) -> Vec<LinkRef> {
        self.linked_rows(from_table, from_record, field_id, target)
            .into_iter()
            .map(|row| LinkRef { row_key: row.key.to_string(), display: display(&row.values, primary) })
            .collect()
    }

    /// The row keys a record links to through a field (any target, any table it is in), in link
    /// order.
    pub(crate) fn linked_keys(&self, from_table: i64, from_record: i64, field_id: i64) -> Vec<String> {
        self.links_from(from_record, field_id)
            .filter(|link| link.from_table == from_table)
            .filter_map(|link| self.record_ids.object(link.to))
            .map(ToString::to_string)
            .collect()
    }
}
