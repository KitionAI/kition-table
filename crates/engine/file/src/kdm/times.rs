//! The times the document keeps of its objects: `createdAt` and `updatedAt` of the base and of
//! each table, field, view and record, so that a file read back answers the times it was saved
//! with.
//!
//! A time is an ISO 8601 UTC string with milliseconds (`2026-12-06T10:00:00.000Z`), except a
//! record's `createdAt`, which is still Unix milliseconds. A member that is not set is left out.
//!
//! `updatedAt` is when a write last changed the object itself: its own members; for a record also
//! its cells and the texts of its long-text cells, for a field its choices, for a view its
//! filters, sorts and groups. The lists of other objects a table or the base holds are not their
//! own members (adding a record does not change its table), and a derived value recomputed is no
//! write of the record. A local write stamps what it changed ([`stamp`]) in its own undo step;
//! imports, merges, undo and redo carry the times of the changes they bring, so replicas agree.

use std::collections::{BTreeSet, HashMap};

use kition_kdm::{Changes, KdmError, ObjectId, Origin, Replica, Tx, UndoScope};
use serde_json::{Value, json};

use super::model::{BASE, CELL_TEXT, CHOICE, FIELD, RECORD, TABLE, VIEW};
use crate::Result;

pub const CREATED_AT: &str = "createdAt";
pub const UPDATED_AT: &str = "updatedAt";

/// The types whose objects keep both times.
pub const TIMED: [&str; 5] = [BASE, TABLE, FIELD, VIEW, RECORD];

/// A view's items: a change of one is a change of the view that lists it.
const VIEW_ITEMS: [&str; 3] = ["filters", "sorts", "groups"];
const VIEW_ITEM_TYPES: [&str; 3] = ["Filter", "Sort", "Group"];

/// A field's lists of choices: a change of a choice is a change of its field.
const FIELD_CHOICES: [&str; 2] = ["choices", "otherChoices"];

/// The base's and a table's own members (not the lists of other objects they hold).
const BASE_OWN: [&str; 5] = ["title", "description", "icon", "color", "meta"];
const TABLE_OWN: [&str; 5] = ["name", "title", "description", "meta", "primaryField"];

/// A time as the document stores it.
pub fn text(millis: i64) -> String {
    kition_time::to_rfc3339(millis)
}

/// A stored time in Unix milliseconds: an ISO 8601 string, or a number of milliseconds.
pub fn millis(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => kition_time::parse_legacy(text),
        _ => None,
    }
}

/// `createdAt` of a new object of `ty`.
fn created_value(ty: &str, millis: i64) -> Value {
    if ty == RECORD { json!(millis) } else { json!(text(millis)) }
}

/// An object's times in Unix milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Times {
    /// 0 when the object has none.
    pub created_at: i64,
    /// Its `createdAt` when it has none.
    pub updated_at: i64,
}

/// The times of `id`, an object of one of the [`TIMED`] types.
pub fn of(replica: &Replica, id: &ObjectId) -> Result<Times> {
    let created_at = millis(&replica.get(id, CREATED_AT)?).unwrap_or_default();
    let updated_at = millis(&replica.get(id, UPDATED_AT)?).unwrap_or(created_at);
    Ok(Times { created_at, updated_at })
}

/// The members `createdAt` and `updatedAt` of a new object made at `created` and last changed at
/// `updated` (the base a new document starts with).
pub fn members(ty: &str, created: i64, updated: i64) -> [(&'static str, Value); 2] {
    [(CREATED_AT, created_value(ty, created)), (UPDATED_AT, json!(text(updated)))]
}

/// Gives `id` the times of a write at `now`: `createdAt` when it has none, and `updatedAt` its
/// `createdAt` when it had none (it is new), else `now`. Writes only what differs.
fn stamp_object(tx: &mut Tx<'_>, id: &ObjectId, now: i64) -> kition_kdm::Result<()> {
    let ty = tx.object_type(id)?;
    let created = match millis(&tx.get(id, CREATED_AT)?) {
        Some(created) => created,
        None => {
            tx.set(id, CREATED_AT, created_value(&ty, now))?;
            now
        }
    };
    let updated = if tx.get(id, UPDATED_AT)?.is_null() { created } else { now };
    let value = json!(text(updated));
    if tx.get(id, UPDATED_AT)? != value {
        tx.set(id, UPDATED_AT, value)?;
    }
    Ok(())
}

/// Gives every object of the [`TIMED`] types that lacks a time the times of a create at `now`
/// (`updatedAt` its `createdAt`): what a create gives and a raw model create may leave out.
/// Writes nothing when every object has them.
pub fn settle(tx: &mut Tx<'_>, now: i64) -> kition_kdm::Result<()> {
    for ty in TIMED {
        for id in tx.objects_of_type(ty) {
            if tx.get(&id, CREATED_AT)?.is_null() || tx.get(&id, UPDATED_AT)?.is_null() {
                stamp_object(tx, &id, now)?;
            }
        }
    }
    Ok(())
}

/// The base's and its tables' own members before a write, to tell after it whether the write
/// changed them or only the lists they hold.
pub struct Before {
    base: Option<ObjectId>,
    own: HashMap<ObjectId, Vec<Value>>,
}

impl Before {
    /// Reads the own members of `base` and of the tables it lists.
    pub fn read(replica: &Replica, base: Option<&ObjectId>) -> Result<Self> {
        let mut own = HashMap::new();
        let base = base.filter(|base| is(replica, base, BASE)).cloned();
        if let Some(base) = &base {
            own.insert(base.clone(), own_members(replica, base, BASE)?);
            for table in replica.list(base, "tables")? {
                if is(replica, &table, TABLE) {
                    let members = own_members(replica, &table, TABLE)?;
                    own.insert(table, members);
                }
            }
        }
        Ok(Self { base, own })
    }
}

fn is(replica: &Replica, id: &ObjectId, ty: &str) -> bool {
    replica.object_type(id).is_ok_and(|found| found == ty)
}

fn own_members(replica: &Replica, id: &ObjectId, ty: &str) -> Result<Vec<Value>> {
    let names: &[&str] = if ty == BASE { &BASE_OWN } else { &TABLE_OWN };
    names.iter().map(|name| Ok(replica.get(id, name)?)).collect()
}

/// The objects whose times a write that changed `changed` stamps (see the module documentation).
fn targets(replica: &Replica, changed: &Changes, before: &Before) -> Result<BTreeSet<ObjectId>> {
    let mut targets = BTreeSet::new();
    let mut owners: Option<HashMap<ObjectId, ObjectId>> = None;
    for id in changed.objects() {
        // A deleted object keeps no times.
        let Ok(ty) = replica.object_type(id) else { continue };
        let target = match ty.as_str() {
            BASE | TABLE => match before.own.get(id) {
                Some(was) if *was == own_members(replica, id, &ty)? && !replica.get(id, CREATED_AT)?.is_null() => None,
                _ => Some(id.clone()),
            },
            FIELD | VIEW | RECORD => Some(id.clone()),
            CELL_TEXT => replica.get(id, "record")?.as_str().map(ObjectId::from_string).filter(|record| is(replica, record, RECORD)),
            other if other == CHOICE || VIEW_ITEM_TYPES.contains(&other) => {
                let owners = match &mut owners {
                    Some(owners) => owners,
                    None => owners.insert(owners_of(replica, before.base.as_ref())?),
                };
                owners.get(id).cloned()
            }
            _ => None,
        };
        targets.extend(target);
    }
    Ok(targets)
}

/// The field listing each choice and the view listing each filter, sort and group, of the
/// tables `base` lists.
fn owners_of(replica: &Replica, base: Option<&ObjectId>) -> Result<HashMap<ObjectId, ObjectId>> {
    let mut owners = HashMap::new();
    let Some(base) = base else { return Ok(owners) };
    for table in replica.list(base, "tables")? {
        if !is(replica, &table, TABLE) {
            continue;
        }
        for (list, items) in [("fields", &FIELD_CHOICES[..]), ("views", &VIEW_ITEMS[..])] {
            for owner in replica.list(&table, list)? {
                if !replica.exists(&owner) {
                    continue;
                }
                for of in items {
                    for item in replica.list(&owner, of)? {
                        owners.entry(item).or_insert_with(|| owner.clone());
                    }
                }
            }
        }
    }
    Ok(owners)
}

fn write_times(tx: &mut Tx<'_>, targets: &BTreeSet<ObjectId>, now: i64) -> kition_kdm::Result<()> {
    for id in targets {
        stamp_object(tx, id, now)?;
    }
    Ok(())
}

/// Stamps the times of what a local write of `origin` at `now` changed (`changed`, the changes of
/// its step; `before`, read before it): in the undo step the write recorded, so that one undo
/// takes the write and its times back together and redo is kept, else (a `system` write, which
/// records no step) as a `system` change of its own, which no undo takes back and which keeps
/// redo too.
pub fn stamp(replica: &mut Replica, changed: &Changes, before: &Before, origin: &Origin, now: i64) -> Result<()> {
    let targets = targets(replica, changed, before)?;
    if targets.is_empty() {
        return Ok(());
    }
    let times = Origin::system("times");
    if let Some(scope) = UndoScope::of(origin.kind) {
        match replica.transact_in_step(scope, &times, |tx| write_times(tx, &targets, now)) {
            Ok(_) => return Ok(()),
            // The write recorded no step (it changed nothing of its own origin).
            Err(KdmError::InvalidValue { ty, .. }) if ty == "$undo" => {}
            Err(err) => return Err(err.into()),
        }
    }
    replica.transact(&times, |tx| write_times(tx, &targets, now))?;
    Ok(())
}
