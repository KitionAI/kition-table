//! The times the document keeps of its objects: `createdAt` and `updatedAt` of the base and of
//! each table, field, view and record, so that a file read back answers the times it was saved
//! with.
//!
//! A time is an ISO 8601 UTC string with milliseconds (`2026-12-06T10:00:00.000Z`, `KitModel`
//! M29). A member that is not set is left out.
//!
//! `updatedAt` is when a write last changed the object itself: its own members; for a record also
//! its cells, the texts of its long-text cells and the records it links to, for a field its
//! choices, for a view its filters, sorts and groups. The lists of other objects a table or the base holds are not their
//! own members (adding a record does not change its table), a derived value recomputed is no
//! write of the record, and neither is a link that goes or comes back with its field or with the
//! record it links to. A local write stamps what it changed ([`stamp`]) in its own undo step;
//! imports, merges, undo and redo carry the times of the changes they bring, so KDM states agree.
//! `updatedAt` only ever goes later ([`Tx::stamp`]): a write by a slower clock than the last one's
//! leaves the time that stands. While others edit the document an undo or a redo is a change of its
//! own to them: it leaves the time that stands and then gets its own, as a write does.

use std::collections::{BTreeSet, HashMap};

use kition_kdm::{Changes, KdmError, KdmState, ObjectId, Origin, Tx, UndoScope};
use serde_json::{Value, json};

use super::model::{BASE, CELL_TEXT, CHOICE, FIELD, LINK, RECORD, TABLE, VIEW};
use crate::Result;
use crate::index::Index;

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

/// A stored time in Unix milliseconds: an RFC 3339 string; anything else is no time.
pub fn millis(value: &Value) -> Option<i64> {
    value.as_str().and_then(kition_time::parse_rfc3339)
}

/// `createdAt` of a new object.
fn created_value(millis: i64) -> Value {
    json!(text(millis))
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
pub fn of(kdm_state: &KdmState, id: &ObjectId) -> Result<Times> {
    let created_at = millis(&kdm_state.get(id, CREATED_AT)?).unwrap_or_default();
    let updated_at = millis(&kdm_state.get(id, UPDATED_AT)?).unwrap_or(created_at);
    Ok(Times { created_at, updated_at })
}

/// The members `createdAt` and `updatedAt` of a new object made at `created` and last changed at
/// `updated` (the base a new document starts with).
pub fn members(created: i64, updated: i64) -> [(&'static str, Value); 2] {
    [(CREATED_AT, created_value(created)), (UPDATED_AT, json!(text(updated)))]
}

/// Gives `id` the times of a write at `now`: `createdAt` when it has none, and `updatedAt` its
/// `createdAt` when it had none (it is new), else `now`, unless it holds a later time. Writes only
/// what differs.
fn stamp_object(tx: &mut Tx<'_>, id: &ObjectId, now: i64) -> kition_kdm::Result<()> {
    tx.object_type(id)?;
    let created = match millis(&tx.get(id, CREATED_AT)?) {
        Some(created) => created,
        None => {
            tx.set(id, CREATED_AT, created_value(now))?;
            now
        }
    };
    let updated = if tx.get(id, UPDATED_AT)?.is_null() { created } else { now };
    tx.stamp(id, UPDATED_AT, json!(text(updated)))?;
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
/// changed them or only the lists they hold, and the index before it, which knows the links the
/// write takes away and the objects deleted before.
pub struct Before<'a> {
    base: Option<ObjectId>,
    own: HashMap<ObjectId, Vec<Value>>,
    index: &'a Index,
}

impl<'a> Before<'a> {
    /// Reads the own members of `base` and of the tables it lists; `index` holds `kdm_state`.
    pub fn read(kdm_state: &KdmState, index: &'a Index, base: Option<&ObjectId>) -> Result<Self> {
        let mut own = HashMap::new();
        let base = base.filter(|base| is(kdm_state, base, BASE)).cloned();
        if let Some(base) = &base {
            own.insert(base.clone(), own_members(kdm_state, base, BASE)?);
            for table in kdm_state.list(base, "tables")? {
                if is(kdm_state, &table, TABLE) {
                    let members = own_members(kdm_state, &table, TABLE)?;
                    own.insert(table, members);
                }
            }
        }
        Ok(Self { base, own, index })
    }

    /// The record that linked through `link`, which the write deleted, to a record that is still
    /// there, through a field that is.
    fn unlinked(&self, kdm_state: &KdmState, link: &ObjectId) -> Option<ObjectId> {
        let link = self.index.link(self.index.link_id(link)?)?;
        let record = |id: i64| self.index.record(id).map(|row| &row.key).filter(|key| is(kdm_state, key, RECORD));
        self.index.field(link.field).filter(|row| is(kdm_state, &row.object, FIELD))?;
        record(link.to)?;
        record(link.from).cloned()
    }

    /// Whether `link`, which the write made, came back with the record it is to or with its field: an
    /// object deleted before the write, whose id the index keeps. One the write made is new to it.
    fn came_back(&self, kdm_state: &KdmState, link: &ObjectId) -> Result<bool> {
        let end = |name: &str| -> Result<ObjectId> { Ok(ObjectId::from_string(kdm_state.get(link, name)?.as_str().unwrap_or_default())) };
        let (to, field) = (self.index.record_ids().id(&end("to")?), self.index.field_ids().id(&end("field")?));
        Ok(to.is_some_and(|id| self.index.record(id).is_none()) || field.is_some_and(|id| self.index.field(id).is_none()))
    }
}

fn is(kdm_state: &KdmState, id: &ObjectId, ty: &str) -> bool {
    kdm_state.object_type(id).is_ok_and(|found| found == ty)
}

fn own_members(kdm_state: &KdmState, id: &ObjectId, ty: &str) -> Result<Vec<Value>> {
    let names: &[&str] = if ty == BASE { &BASE_OWN } else { &TABLE_OWN };
    names.iter().map(|name| Ok(kdm_state.get(id, name)?)).collect()
}

/// The objects whose times a write that changed `changed` stamps (see the module documentation).
fn targets(kdm_state: &KdmState, changed: &Changes, before: &Before<'_>) -> Result<BTreeSet<ObjectId>> {
    let mut targets = BTreeSet::new();
    let mut owners: Option<HashMap<ObjectId, ObjectId>> = None;
    for id in changed.objects() {
        // A deleted object keeps no times; a deleted link changed the record it linked from.
        let Ok(ty) = kdm_state.object_type(id) else {
            targets.extend(before.unlinked(kdm_state, id));
            continue;
        };
        let target = match ty.as_str() {
            BASE | TABLE => match before.own.get(id) {
                Some(was) if *was == own_members(kdm_state, id, &ty)? && !kdm_state.get(id, CREATED_AT)?.is_null() => None,
                _ => Some(id.clone()),
            },
            FIELD | VIEW | RECORD => Some(id.clone()),
            LINK if before.came_back(kdm_state, id)? => None,
            CELL_TEXT | LINK => {
                let member = if ty == LINK { "from" } else { "record" };
                kdm_state.get(id, member)?.as_str().map(ObjectId::from_string).filter(|record| is(kdm_state, record, RECORD))
            }
            other if other == CHOICE || VIEW_ITEM_TYPES.contains(&other) => {
                let owners = match &mut owners {
                    Some(owners) => owners,
                    None => owners.insert(owners_of(kdm_state, before.base.as_ref())?),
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
fn owners_of(kdm_state: &KdmState, base: Option<&ObjectId>) -> Result<HashMap<ObjectId, ObjectId>> {
    let mut owners = HashMap::new();
    let Some(base) = base else { return Ok(owners) };
    for table in kdm_state.list(base, "tables")? {
        if !is(kdm_state, &table, TABLE) {
            continue;
        }
        for (list, items) in [("fields", &FIELD_CHOICES[..]), ("views", &VIEW_ITEMS[..])] {
            for owner in kdm_state.list(&table, list)? {
                if !kdm_state.exists(&owner) {
                    continue;
                }
                for of in items {
                    for item in kdm_state.list(&owner, of)? {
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

/// A draft's merge that changed `changed`: a record of which the repair left nothing but the time the draft
/// gave it (each link it made is gone with the record it linked to) gets back the time it had in `was`,
/// before the merge, so that a merge that changes nothing is none.
pub(super) fn unchanged(tx: &mut Tx<'_>, was: &KdmState, changed: &BTreeSet<ObjectId>) -> kition_kdm::Result<()> {
    let holder = |ty: &str, member: &dyn Fn(&str) -> kition_kdm::Result<Value>| -> kition_kdm::Result<Option<ObjectId>> {
        let name = match ty {
            LINK => "from",
            CELL_TEXT => "record",
            _ => return Ok(None),
        };
        Ok(member(name)?.as_str().map(ObjectId::from_string))
    };
    let (mut records, mut edited) = (Vec::new(), BTreeSet::new());
    for id in changed {
        let (now, then) = (tx.object_type(id).ok(), was.object_type(id).ok());
        if now.as_deref() == Some(RECORD) && then.as_deref() == Some(RECORD) {
            if tx.map_entries(id, "values")? == was.map_entries(id, "values")? {
                records.push(id);
            }
            continue;
        }
        // A link or a long text that is there, or was, is its record's.
        if let Some(ty) = &now {
            edited.extend(holder(ty, &|name| tx.get(id, name))?);
        }
        if let Some(ty) = &then {
            edited.extend(holder(ty, &|name| was.get(id, name))?);
        }
    }
    for id in records.into_iter().filter(|id| !edited.contains(*id)) {
        tx.set(id, UPDATED_AT, was.get(id, UPDATED_AT)?)?;
    }
    Ok(())
}

/// Stamps the times of what a local write of `origin` at `now` changed (`changed`, the changes of
/// its step; `before`, read before it): in the undo step the write recorded, so that one undo
/// takes the write and its times back together and redo is kept, else (a `system` write, which
/// records no step) as a `system` change of its own, which no undo takes back and which keeps
/// redo too.
pub fn stamp(kdm_state: &mut KdmState, changed: &Changes, before: &Before<'_>, origin: &Origin, now: i64) -> Result<()> {
    let targets = targets(kdm_state, changed, before)?;
    if targets.is_empty() {
        return Ok(());
    }
    let times = Origin::system("times");
    if let Some(scope) = UndoScope::of(origin.kind) {
        match kdm_state.transact_in_step(scope, &times, |tx| write_times(tx, &targets, now)) {
            Ok(_) => return Ok(()),
            // The write recorded no step (it changed nothing of its own origin).
            Err(KdmError::InvalidValue { ty, .. }) if ty == "$undo" => {}
            Err(err) => return Err(err.into()),
        }
    }
    kdm_state.transact(&times, |tx| write_times(tx, &targets, now))?;
    Ok(())
}
