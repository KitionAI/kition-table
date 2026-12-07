//! The integer ids a document's objects get when it is opened: creation order.
//!
//! Tables, fields, views and records are numbered, kind by kind, in the order of their object ids:
//! a UUID v7 sorts by the time it was made, so an object made later gets a later id, whoever made
//! it, and a document saved and opened again gives every object the id it had (an object deleted
//! before the save leaves a gap no longer: later ones move up). Ids that are no UUID v7 come
//! after, in the order of their text. Within a session new objects take the next id and deleted
//! ones keep theirs ([`super::IdMap`]).
//!
//! The objects numbered are those a rebuild gives rows: the base's live tables, the live fields
//! and views each lists (one listed twice counted once), and the live records the tables list.
//! [`super::Index::build`] numbers them with [`creation_ids`] ([`assign_creation_ids`]).

use std::collections::{HashMap, HashSet};

use kition_kdm::{ObjectId, Replica};

use crate::Result;
use crate::kdm::read::ModelView;

/// The ids of each kind of object a document's open gives.
#[derive(Debug, Default, Clone)]
pub(crate) struct CreationIds {
    pub tables: HashMap<ObjectId, i64>,
    pub fields: HashMap<ObjectId, i64>,
    pub views: HashMap<ObjectId, i64>,
    pub records: HashMap<ObjectId, i64>,
}

/// The sort key of an object id: UUIDs v7 first, by their text (which is their time), then the
/// others by their text.
fn creation_key(id: &ObjectId) -> (bool, &str) {
    let v7 = uuid::Uuid::parse_str(id.as_str()).is_ok_and(|uuid| uuid.get_version_num() == 7);
    (!v7, id.as_str())
}

/// `objects` numbered from 1 in creation order.
fn numbered(mut objects: Vec<ObjectId>) -> HashMap<ObjectId, i64> {
    objects.sort_by(|a, b| creation_key(a).cmp(&creation_key(b)));
    objects.into_iter().zip(1..).collect()
}

/// The items of a list naming existing objects, first occurrence only.
fn live(replica: &Replica, id: &ObjectId, field: &str) -> Result<Vec<ObjectId>> {
    let mut seen = HashSet::new();
    Ok(replica.list(id, field)?.into_iter().filter(|item| replica.exists(item) && seen.insert(item.clone())).collect())
}

/// Every object of `lists` once.
fn union(lists: impl IntoIterator<Item = Vec<ObjectId>>) -> Vec<ObjectId> {
    let mut seen = HashSet::new();
    lists.into_iter().flatten().filter(|item| seen.insert(item.clone())).collect()
}

/// The ids an open of `replica` gives (see the module documentation).
pub(crate) fn creation_ids(replica: &Replica) -> Result<CreationIds> {
    let tables = match ModelView::new(replica).base() {
        Some(base) => live(replica, &base, "tables")?,
        None => Vec::new(),
    };
    let per_table = |field: &str| -> Result<Vec<ObjectId>> {
        let mut lists = Vec::with_capacity(tables.len());
        for table in &tables {
            lists.push(live(replica, table, field)?);
        }
        Ok(union(lists))
    };
    let (fields, views, records) = (per_table("fields")?, per_table("views")?, per_table("records")?);
    Ok(CreationIds { tables: numbered(tables), fields: numbered(fields), views: numbered(views), records: numbered(records) })
}

/// Gives `index`'s id maps the ids an open of `replica` gives, kind by kind, before anything else
/// is numbered.
pub(crate) fn assign_creation_ids(index: &mut super::Index, replica: &Replica) -> Result<()> {
    let order = creation_ids(replica)?;
    for (ids, numbered) in [
        (&mut index.table_ids, &order.tables),
        (&mut index.field_ids, &order.fields),
        (&mut index.view_ids, &order.views),
        (&mut index.record_ids, &order.records),
    ] {
        let mut objects: Vec<(&ObjectId, &i64)> = numbered.iter().collect();
        objects.sort_by_key(|(_, id)| **id);
        for (object, _) in objects {
            ids.assign(object);
        }
    }
    Ok(())
}
