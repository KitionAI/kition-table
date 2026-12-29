//! The write path of [`TableFile`]: every mutation is one KDM transaction, applied to the index.
//!
//! A write runs the transaction on the KDM state, repairs what it changed when it can break the
//! model's rules (imports, merges, undo and redo can bring back what others changed meanwhile: a
//! name since taken), stamps the times of a local write, applies what changed to the index
//! ([`Index::apply_with_history`], whose report is the write's [`TableChange`]), and notes the
//! version it reached in the session's origin log. On a failure, the index's refusal included (a
//! KDM state with two tables or two fields of one name), the KDM state is taken back to the version
//! before the write ([`KdmState::take_back_to`]): an error leaves nothing behind.

use std::collections::BTreeSet;

use kition_kdm::{Changes, KdmState, ObjectId, Origin, OriginKind, Tx, UndoScope, Version};
use kition_time::now_millis;

use super::model;
use super::ops::{CreateAt, TableOp};
use super::options::IdKind;
use super::read::ModelView;
use super::{repair, times};
use crate::file;
use crate::index::{Index, TableChange};
use crate::session::Session;
use crate::{Result, TableFile, TableFileError};

impl TableFile {
    /// The origin of this handle's transactions; the default is `system:unknown`, which is no
    /// undo step.
    pub fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
        self.author = None;
    }

    /// The origin of a person nobody named, `person:kit`; a record they add is by `person:local`, as a comment is.
    pub fn set_unnamed_person(&mut self) {
        self.set_origin(Origin::person("kit"));
        self.author = Some("person:local");
    }

    /// Runs `step` with `origin`, and puts back the one there was.
    pub fn with_origin<T, R>(this: &mut T, file: impl Fn(&mut T) -> &mut TableFile, origin: Origin, step: impl FnOnce(&mut T) -> R) -> R {
        let previous = (std::mem::replace(&mut file(this).origin, origin), file(this).author.take());
        let answer = step(this);
        (file(this).origin, file(this).author) = previous;
        answer
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// What the last successful write changed, as the index reported it, once. The writes of an
    /// undo group are one step, and are told as one: what all of them changed.
    pub fn take_last_change(&mut self) -> Option<TableChange> {
        TableChange::of_writes(std::mem::take(&mut self.last_change))
    }

    /// Runs `f` as one transaction with this handle's origin. See the module documentation.
    pub(crate) fn commit<R>(&mut self, f: impl FnOnce(&mut Tx<'_>) -> Result<R>) -> Result<(R, TableChange)> {
        let origin = self.origin.clone();
        self.commit_as(&origin, f)
    }

    /// [`TableFile::commit`] with another origin.
    pub(crate) fn commit_as<R>(&mut self, origin: &Origin, f: impl FnOnce(&mut Tx<'_>) -> Result<R>) -> Result<(R, TableChange)> {
        self.commit_with(origin, true, f)
    }

    /// [`TableFile::commit_as`]; with `stamp`, the objects it changed get the times of the write
    /// ([`times::stamp`]), unless `origin` is an `import`.
    fn commit_with<R>(&mut self, origin: &Origin, stamp: bool, f: impl FnOnce(&mut Tx<'_>) -> Result<R>) -> Result<(R, TableChange)> {
        let label = origin.encode();
        let stamp = stamped(origin, stamp);
        self.write(&label, false, no_step, stamp, |kdm_state| model::transact(kdm_state, origin, f)).map(|(value, change, _)| (value, change))
    }

    /// In a live session two writers can be first to type into a sparse long-text
    /// cell. Give both the same text object, outside either person's undo step.
    /// The allocation and the actual edit are one write.
    pub(crate) fn commit_cells<R>(
        &mut self,
        prepare: impl FnOnce(&mut Tx<'_>) -> Result<()>,
        edit: impl FnOnce(&mut Tx<'_>) -> Result<R>,
    ) -> Result<(R, TableChange)> {
        if !self.ordered {
            return self.commit(edit);
        }
        let origin = self.origin.clone();
        self.write(&origin.encode(), false, no_step, stamped(&origin, true), |kdm_state| {
            model::transact(kdm_state, &Origin::system("cell-text"), prepare)?;
            model::transact(kdm_state, &origin, edit)
        })
        .map(|(value, change, _)| (value, change))
    }

    /// The history label of this handle's writes, and who added the records they make unless
    /// [`TableFile::created_by`] says another name: the
    /// principal, an agent acting for a person (`person:<p>`) as `agent:<p>` (the SDK's rule for a
    /// comment's author), or nothing for `system` writes (as the legacy writers left it).
    pub fn actor(&self) -> String {
        if self.origin.kind == OriginKind::System { String::new() } else { kition_kit::comments::author_of(&self.origin) }
    }

    /// Who added a record that this handle's commands make: the [`TableFile::actor`], or
    /// `person:local` for a person nobody named ([`TableFile::set_unnamed_person`]).
    pub(crate) fn created_by(&self) -> String {
        self.author.map_or_else(|| self.actor(), str::to_owned)
    }

    /// Runs `step` as one write (see the module documentation); with `repair_after`, what it
    /// changed is repaired: in the undo step the step recorded when `in_step` finds one in its
    /// value (a draft's merge: [`repair::run_since_in_step`], the value's scope then the step's
    /// after the repair), else in a `system:repair` change of its own. With `stamp` (a local
    /// write's origin), what it changed gets the write's times ([`times::stamp`]). Answers the
    /// step's value, what the index reported, and whether the repair wrote anything.
    fn write<R>(
        &mut self,
        label: &str,
        repair_after: bool,
        in_step: InStep<R>,
        stamp: Option<Origin>,
        step: impl FnOnce(&mut KdmState) -> Result<R>,
    ) -> Result<(R, TableChange, bool)> {
        self.writable()?;
        let actor = self.actor();
        let now = now_millis();
        let start = self.kdm_state.version();
        let outcome = (|| {
            let stamp = match &stamp {
                Some(origin) => Some((origin, times::Before::read(&self.kdm_state, &self.index, self.base.as_ref())?)),
                None => None,
            };
            write_in(&mut self.kdm_state, &mut self.repair_index, repair_after, in_step, stamp, now, step)
        })();
        let (value, repaired, changed) = match outcome {
            Ok(written) => written,
            Err(err) => {
                self.take_back(&start);
                return Err(err);
            }
        };
        // The index takes what the write changed, and the session the record history of it. A
        // write the index refuses (an unrepaired KDM state) is taken back.
        let indexed = match self.index.apply_with_history(&self.kdm_state, &changed) {
            Ok((indexed, events)) => {
                self.session.log(events, &actor, now);
                indexed
            }
            Err(err) => {
                self.index_change = None;
                self.take_back(&start);
                // What the index applied before it failed goes too.
                let _ = self.index.apply_all(&self.kdm_state);
                return Err(err);
            }
        };
        if !start.includes(&self.kdm_state.version()) {
            self.session.record_origin(self.kdm_state.version(), label);
        }
        if self.base.is_none() {
            self.base = ModelView::new(&self.kdm_state).base();
        }
        self.index_change = Some(indexed.clone());
        if !self.kdm_state.in_undo_group() {
            self.last_change.clear();
        }
        self.last_change.push(indexed.clone());
        Ok((value, indexed, repaired))
    }

    /// Takes the KDM state back to `start`, the version before a write that failed: the index
    /// never took the write, so it holds that state already. When the KDM state cannot be taken
    /// back, the index takes the KDM state as it is instead, so the two still agree.
    fn take_back(&mut self, start: &Version) {
        if start.includes(&self.kdm_state.version()) {
            self.kdm_state.take_changes();
            return;
        }
        // The repair's record of the document may hold what the write did.
        self.repair_index = repair::RepairIndex::default();
        let taken = self.kdm_state.take_back_to(start).is_ok();
        let changed = self.kdm_state.take_changes();
        if !taken {
            self.index_change = None;
            if self.index.apply(&self.kdm_state, &changed).is_err() {
                let _ = self.index.apply_all(&self.kdm_state);
            }
        }
        self.base = file::find_base(&self.index, &self.kdm_state);
    }

    /// Runs `f` as one transaction of the KDM state as `origin`, like every write: for writes the
    /// model has no function for, such as a file's state written over the KDM state
    /// (`kition_kit::session::write_state`, when a file read again was saved from changes this
    /// KDM state lacks).
    /// The write brings the times it writes: nothing is stamped.
    pub fn transact_as<R>(&mut self, origin: &Origin, f: impl FnOnce(&mut Tx<'_>) -> Result<R>) -> Result<(R, TableChange)> {
        self.commit_with(origin, false, f)
    }

    /// Takes a draft's changes (made on another KDM state of this document, forked from it) in as
    /// one transaction of `origin` (`KdmState::merge_changes_repaired`: one undo step of the person
    /// unless `origin` is `system` or `import`), like every write. This kit's
    /// repair runs in the merge's own change (a field renamed `name_2`, a link whose end is gone
    /// deleted), so one undo of the person takes the merge and its repair back to the exact state
    /// before it, and a merge the repair takes back entirely records nothing (no change, the
    /// version stays, no undo step). A draft that changed a field this document changed since it
    /// was made, or an object this document deleted, is refused ([`TableFileError::Kdm`], `stale`)
    /// and changes nothing; so is one that links a record through a single-link field to another
    /// record than this document does since. Answers the change and the undo scope the merge's step was recorded in
    /// (`DraftMerge::scope`: the person's, even for an agent's draft; `None` when no step was
    /// recorded).
    pub fn merge_kdm_state_changes(&mut self, changes: &[u8], origin: &Origin) -> Result<(TableChange, Option<UndoScope>)> {
        self.writable()?;
        let label = origin.encode();
        let previous = std::mem::replace(&mut self.origin, origin.clone());
        let written = self.write(&label, true, merge_step, None, |kdm_state| {
            let was = kdm_state.fork(kdm_state.actor())?;
            Ok(kdm_state.merge_changes_repaired(changes, origin, |tx, changed| repair_draft(tx, &was, changed))?.scope)
        });
        self.origin = previous;
        written.map(|(scope, change, _)| (change, scope))
    }

    /// What taking a draft's changes in ([`TableFile::merge_kdm_state_changes`]) would change in the
    /// document now, without changing it (`compareChanges`): the merge and this kit's repair run
    /// on a copy of the KDM state (`KdmState::compare_changes_repaired`), so the comparison is what
    /// accepting the draft gives, the repair's writes included (a field renamed `name_2`, a link
    /// whose end is gone deleted). Refuses what the merge refuses.
    pub fn compare_kdm_state_changes(&self, changes: &[u8]) -> Result<kition_kdm::diff::StateDiff> {
        Ok(self.kdm_state.compare_changes_repaired(changes, |tx, changed| repair_draft(tx, &self.kdm_state, changed))?)
    }

    /// The document's canonical state after taking a draft's changes in, repaired as
    /// [`TableFile::merge_kdm_state_changes`] repairs it, without changing anything
    /// (`KdmState::merged_state_repaired`).
    pub fn merged_kdm_state_state(&self, changes: &[u8]) -> Result<serde_json::Value> {
        Ok(self.kdm_state.merged_state_repaired(changes, |tx, changed| repair_draft(tx, &self.kdm_state, changed))?)
    }

    /// Makes `kdm_state` (the KDM state a host stored for this document, with its history, the file
    /// taken into it: `kition_kit::session::take_file`) this handle's: repaired, and applied to
    /// the index whole, so the integer ids of objects that stay are kept. Undo history starts
    /// anew. A KDM state of another document is [`TableFileError::Invalid`].
    pub fn adopt_kdm_state(&mut self, mut kdm_state: KdmState) -> Result<TableChange> {
        self.writable()?;
        if kdm_state.doc_id() != self.kdm_state.doc_id() {
            return Err(TableFileError::invalid("the KDM state is of another document"));
        }
        let same = self.kdm_state.same_state(&kdm_state);
        let changed = kdm_state.take_changed();
        if !same {
            repair::run(&mut kdm_state, &changed)?;
        }
        kdm_state.take_changed();
        // Applied to a copy first: a KDM state the index refuses changes nothing.
        if !same {
            let mut index = self.index.clone();
            index.apply_all(&kdm_state)?;
            self.index = index;
        }
        self.repair_index = repair::RepairIndex::default();
        self.floor = kdm_state.version();
        self.session_start = kdm_state.version();
        self.kdm_state = kdm_state;
        self.base = file::find_base(&self.index, &self.kdm_state);
        // Every live table, view and record: a reader's state may differ from it anywhere.
        let change = self.index.everything();
        self.index_change = Some(change.clone());
        self.last_change = vec![change.clone()];
        Ok(change)
    }

    /// Refuses writes on a handle opened read-only.
    pub(crate) fn writable(&self) -> Result<()> {
        match &self.read_only {
            Some(reason) => Err(TableFileError::ReadOnly(reason.clone())),
            None => Ok(()),
        }
    }

    /// Applies every op as one transaction (one undo step). Answers the row keys
    /// `records.create` ops created, in order, and what the write projected.
    pub fn transact(&mut self, ops: &[TableOp]) -> Result<(Vec<String>, TableChange)> {
        self.writable()?;
        let resolved = ops.iter().map(|op| self.resolve_op(op)).collect::<Result<Vec<_>>>()?;
        let now = now_millis();
        let created_by = self.created_by();
        self.commit_cells(
            |tx| {
                for op in &resolved {
                    if let Resolved::Cells(_, edits, _, _) = op {
                        for (record, values) in edits {
                            super::cells::prepare_live_texts(tx, record, values)?;
                        }
                    }
                }
                Ok(())
            },
            |tx| {
                let mut created = Vec::new();
                for op in &resolved {
                    match op {
                        Resolved::Cells(table, edits, links, texts) => {
                            model::set_cells_known(tx, table, edits, texts)?;
                            let records: Vec<ObjectId> = edits.iter().map(|(record, _)| record.clone()).collect();
                            link_records(tx, &records, links)?;
                        }
                        Resolved::Create(table, at, rows, links) => {
                            let ids = model::create_records(tx, table, at.as_ref(), rows, now, &created_by)?;
                            link_records(tx, &ids, links)?;
                            for id in ids {
                                created.push(id.to_string());
                            }
                        }
                        Resolved::Delete(table, records) => {
                            model::delete_records(tx, table, records)?;
                        }
                        Resolved::Move(table, records, before) => {
                            model::move_records(tx, table, records, before.as_ref())?;
                        }
                        Resolved::MoveFields(table, fields, to_index) => {
                            model::move_fields(tx, table, fields, *to_index)?;
                        }
                    }
                }
                Ok(created)
            },
        )
    }

    fn resolve_op(&self, op: &TableOp) -> Result<Resolved> {
        Ok(match op {
            TableOp::CellsSet { table_id, records } => {
                let table = table_object(&self.index, *table_id)?;
                let names = field_objects_by_name(&self.index, *table_id);
                let link_fields = LinkFields::read(&self.index, *table_id);
                let mut edits = Vec::with_capacity(records.len());
                let mut links = Vec::with_capacity(records.len());
                for edit in records {
                    let (cells, link_cells) = link_fields.split(&self.index, &edit.values)?;
                    edits.push((ObjectId::from_string(edit.row_key.clone()), by_field_id(&names, &cells)));
                    links.push(link_cells);
                }
                let texts = super::cells::Texts::of_records(&self.kdm_state, edits.iter().map(|(record, _)| record));
                Resolved::Cells(table, edits, links, texts)
            }
            TableOp::RecordsCreate { table_id, at, records } => {
                let table = table_object(&self.index, *table_id)?;
                let names = field_objects_by_name(&self.index, *table_id);
                let at = at.as_ref().map(|at| match at {
                    CreateAt::Before(key) => model::Anchor::Before(ObjectId::from_string(key)),
                    CreateAt::After(key) => model::Anchor::After(ObjectId::from_string(key)),
                });
                let link_fields = LinkFields::read(&self.index, *table_id);
                let mut rows = Vec::with_capacity(records.len());
                let mut links = Vec::with_capacity(records.len());
                for values in records {
                    let (cells, link_cells) = link_fields.split(&self.index, values)?;
                    rows.push(by_field_id(&names, &cells));
                    links.push(link_cells);
                }
                Resolved::Create(table, at, rows, links)
            }
            TableOp::RecordsDelete { table_id, row_keys } => {
                Resolved::Delete(table_object(&self.index, *table_id)?, row_keys.iter().map(ObjectId::from_string).collect())
            }
            TableOp::RecordsMove { table_id, row_keys, before } => Resolved::Move(
                table_object(&self.index, *table_id)?,
                row_keys.iter().map(ObjectId::from_string).collect(),
                before.as_ref().map(ObjectId::from_string),
            ),
            TableOp::FieldsMove { table_id, field_ids, to_index } => Resolved::MoveFields(
                table_object(&self.index, *table_id)?,
                field_ids.iter().map(|id| field_object(&self.index, *table_id, *id)).collect::<Result<Vec<_>>>()?,
                *to_index,
            ),
        })
    }

    /// The undo scope of this handle (KitModel M12a): its origin's, so an agent's handle undoes only
    /// the agent's steps and a person's only the person's; `system` and `import` writes have none
    /// and undo as the person.
    pub fn undo_scope(&self) -> UndoScope {
        UndoScope::of(self.origin.kind).unwrap_or(UndoScope::Person)
    }

    /// Undoes this handle's last undo step; `false` when there was none.
    pub fn undo(&mut self) -> Result<(bool, TableChange)> {
        self.undo_in(self.undo_scope())
    }

    /// Undoes the last step of `scope`, keeping the other scope's later steps (engine rule E14a).
    pub fn undo_in(&mut self, scope: UndoScope) -> Result<(bool, TableChange)> {
        self.writable()?;
        let label = self.origin.clone().with_label("undo").encode();
        // An undo can bring back what others changed meanwhile (a name since taken): repaired.
        let (outcome, change, _) = self.write(&label, true, no_step, self.stepped_live(), |kdm_state| Ok(kdm_state.undo_in(scope)?))?;
        Ok((outcome.is_done(), change))
    }

    /// Redoes the last undone step; `false` when there was none.
    pub fn redo(&mut self) -> Result<(bool, TableChange)> {
        self.redo_in(self.undo_scope())
    }

    /// Redoes the last undone step of `scope`, like [`TableFile::undo_in`].
    pub fn redo_in(&mut self, scope: UndoScope) -> Result<(bool, TableChange)> {
        self.writable()?;
        let label = self.origin.clone().with_label("redo").encode();
        let (outcome, change, _) = self.write(&label, true, no_step, self.stepped_live(), |kdm_state| Ok(kdm_state.redo_in(scope)?))?;
        Ok((outcome.is_done(), change))
    }

    /// Who stamps the times of an undo or a redo: nobody, for it brings back the times of the step it
    /// takes back; while others edit the document it is a change like any other to them, and its time
    /// is now ([`times`]).
    fn stepped_live(&self) -> Option<Origin> {
        self.ordered.then(|| Origin::system("undo"))
    }

    /// Whether this handle's scope has a step to undo.
    pub fn can_undo(&self) -> bool {
        self.kdm_state.can_undo_in(self.undo_scope())
    }

    /// Whether this handle's scope has a step to redo.
    pub fn can_redo(&self) -> bool {
        self.kdm_state.can_redo_in(self.undo_scope())
    }

    /// Whether `scope` has a step to undo (`undo` true) or redo.
    pub fn can_step_in(&self, scope: UndoScope, undo: bool) -> bool {
        if undo { self.kdm_state.can_undo_in(scope) } else { self.kdm_state.can_redo_in(scope) }
    }

    /// The writes until [`TableFile::end_undo_group`] undo as one step (each is still its own
    /// write). Groups do not nest.
    pub fn begin_undo_group(&mut self) -> Result<()> {
        self.kdm_state.begin_undo_group()?;
        self.last_change.clear();
        Ok(())
    }

    pub fn end_undo_group(&mut self) {
        self.kdm_state.end_undo_group();
    }

    /// The index and the session as they are now, for [`TableFile::cancel_undo_group`] to put back.
    pub fn before_group(&self) -> BeforeGroup {
        BeforeGroup { index: self.index.clone(), session: self.session.clone() }
    }

    /// Takes the open undo group back and ends it, as if none of its writes had been made: for
    /// several writes that are one edit, one of which was refused. The KDM state is at the version
    /// the group began at, and what could be undone and redone before it still can
    /// ([`KdmState::cancel_undo_group`]); the index and the session are `before`'s, taken before
    /// the group's first write. An error leaves the group open and its writes made.
    pub fn cancel_undo_group(&mut self, before: BeforeGroup) -> Result<()> {
        self.kdm_state.cancel_undo_group()?;
        self.kdm_state.take_changes();
        self.index = before.index;
        self.session = before.session;
        self.index_change = None;
        self.last_change.clear();
        // The repair's record of the document may hold what the writes did.
        self.repair_index = repair::RepairIndex::default();
        self.base = file::find_base(&self.index, &self.kdm_state);
        Ok(())
    }

    /// This handle's KDM state version, the `since` a peer passes to
    /// [`TableFile::export_kdm_state_changes`] to get only what it lacks.
    pub fn kdm_state_version(&self) -> Version {
        self.kdm_state.version()
    }

    /// The KDM state's changes a KDM state at `since` lacks; every change from [`Version::empty`].
    pub fn export_kdm_state_changes(&self, since: &Version) -> Result<Vec<u8>> {
        Ok(self.kdm_state.export_changes(since)?)
    }

    /// Merges changes another KDM state of this document exported (a co-editor's, relayed through
    /// a sync room): imported with an `import` origin, so it is never an undo step and the undo
    /// history of this handle's own edits survives it; then repaired and applied to the index like
    /// any other write. Changes already known change nothing (an empty
    /// change). Changes of another document are refused ([`TableFileError::Kdm`]).
    pub fn import_kdm_state_changes(&mut self, changes: &[u8]) -> Result<KdmStateImport> {
        self.writable()?;
        let live = kition_kdm::live_port::LiveRequest::from_import(changes);
        let ordered = live.is_some();
        let import = Origin::new(OriginKind::Import, IMPORT_PRINCIPAL);
        let previous = std::mem::replace(&mut self.origin, import.clone());
        let written = self.write(&import.encode(), !ordered, no_step, None, |kdm_state| {
            if let Some(request) = live {
                request.apply(kdm_state, repair_merged)?;
            } else {
                kdm_state.import_changes(changes)?;
            }
            Ok(())
        });
        self.origin = previous;
        let ((), change, repaired) = written?;
        self.ordered |= ordered;
        Ok(KdmStateImport { change, repaired })
    }
}

/// What a group of writes changes beside the KDM state ([`TableFile::before_group`]).
pub struct BeforeGroup {
    index: Index,
    session: Session,
}

/// The principal of [`TableFile::import_kdm_state_changes`]'s `import` origin.
pub const IMPORT_PRINCIPAL: &str = "sync";

/// What [`TableFile::import_kdm_state_changes`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KdmStateImport {
    /// What the index reported.
    pub change: TableChange,
    /// Whether the repair after the import wrote anything: changes of this KDM state's own that
    /// the peers lack, so they must be exported to them like a local edit.
    pub repaired: bool,
}

/// Where a write's value holds the undo scope its step recorded, for the repair after it to join
/// that step ([`TableFile::write`]): `None` for a write whose repair is a change of its own.
type InStep<R> = fn(&mut R) -> Option<&mut Option<UndoScope>>;

/// The origin whose write is stamped ([`times::stamp`]): a local write's, never an import's.
fn stamped(origin: &Origin, stamp: bool) -> Option<Origin> {
    (stamp && origin.kind != OriginKind::Import).then(|| origin.clone())
}

/// A write whose repair, if any, is a `system:repair` change of its own.
fn no_step<R>(_: &mut R) -> Option<&mut Option<UndoScope>> {
    None
}

/// A draft's merge: its value is the scope of the step it recorded.
fn merge_step(scope: &mut Option<UndoScope>) -> Option<&mut Option<UndoScope>> {
    Some(scope)
}

/// The body of one write: answers the step's value, whether the repair wrote anything, and what
/// the write changed (for the index).
///
/// The repair after the step covers only what the step changed ([`repair::run_since`]): the state
/// before it is repaired, since every write is (local model writes keep the rules, and imports,
/// undo, and redo are repaired here). After a step that recorded an undo step `in_step` names,
/// the repair joins that step ([`repair::run_since_in_step`]).
///
/// With `stamp` (a local write's origin, and the base's and tables' own members before it), what
/// the step changed gets the times of the write ([`times::stamp`]).
fn write_in<R>(
    kdm_state: &mut KdmState,
    index: &mut repair::RepairIndex,
    repair_after: bool,
    in_step: InStep<R>,
    stamp: Option<(&Origin, times::Before<'_>)>,
    now: i64,
    step: impl FnOnce(&mut KdmState) -> Result<R>,
) -> Result<(R, bool, Changes)> {
    // Changes nothing has taken yet (none, after a successful write) are applied with this one.
    let mut changed = kdm_state.take_changes();
    let before = if repair_after { Some(index.before(kdm_state)?) } else { None };
    let stepped_from = kdm_state.version();
    let mut value = step(kdm_state)?;
    let stepped = kdm_state.take_changes();
    let stepped_structure = structural(&stepped);
    index.advance(&stepped_from, kdm_state, &stepped_structure);
    let mut repaired = false;
    if let Some(before) = before {
        let scope = in_step(&mut value);
        let (wrote, fixed) = match (scope.as_deref().copied().flatten(), scope) {
            (Some(step), Some(scope)) => {
                let (wrote, fixed, kept) = repair::run_since_in_step(kdm_state, &stepped_structure, &before, index, step)?;
                *scope = kept;
                (wrote, fixed)
            }
            _ => repair::run_since(kdm_state, &stepped_structure, &before, index)?,
        };
        repaired = wrote;
        changed.extend(Changes::from(fixed));
    }
    let stamped_only = match stamp {
        Some((origin, before)) => {
            let from = kdm_state.version();
            times::stamp(kdm_state, &stepped, &before, origin, now)?;
            let stamped = kdm_state.take_changes();
            index.advance(&from, kdm_state, &structural(&stamped));
            stamped.into_objects()
        }
        None => BTreeSet::new(),
    };
    changed.extend(stepped);
    // An object the step changed is applied whole or from its cells, its times read from the
    // KDM state either way; one changed only by the stamp (the field of a renamed choice) is added.
    for id in stamped_only {
        if !changed.objects().contains(&id) {
            changed.insert_object(id);
        }
    }
    Ok((value, repaired, changed))
}

/// This kit's repair of a draft's merge, in the merge's own change: the full pass
/// ([`repair::repair`]), both for a draft's preview (on a copy of the KDM state) and for the merge
/// itself ([`TableFile::merge_kdm_state_changes`]), so the preview is what the merge gives.
fn repair_merged(tx: &mut Tx<'_>, changed: &BTreeSet<ObjectId>) -> kition_kdm::Result<()> {
    repair::repair(tx, changed).map(|_| ()).map_err(|err| kition_kdm::KdmError::Engine(err.to_string()))
}

/// [`repair_merged`] of a draft: two values set in one register refuse the merge, and so do two
/// records set in one single-link field, whose links are objects of their own that no rule of the
/// KDM state compares. Without this the repair would keep one of the two and say nothing. The
/// document was `was` before the merge.
fn repair_draft(tx: &mut Tx<'_>, was: &KdmState, changed: &BTreeSet<ObjectId>) -> kition_kdm::Result<()> {
    let engine = |err: TableFileError| kition_kdm::KdmError::Engine(err.to_string());
    if let Some((record, field)) = repair::set_apart(tx, changed).map_err(engine)? {
        return Err(kition_kdm::KdmError::Stale(format!(
            "the draft collides with the document's changes since it was made: {record} links to one record through field {field}, and both set another one"
        )));
    }
    repair_merged(tx, changed)?;
    times::unchanged(tx, was, changed)
}

/// The changed objects a repair looks at: those with changes other than writes to keys of map
/// fields. Cells, column widths and hidden columns, and dashboard widgets never break a list,
/// orphan an object, name a base, or decide a link.
fn structural(changes: &Changes) -> BTreeSet<ObjectId> {
    changes.objects().iter().filter(|id| changes.map_writes(id).is_none()).cloned().collect()
}

/// An op with its integer ids and field names resolved to object ids.
enum Resolved {
    /// With the records' long texts as they read before the write.
    Cells(ObjectId, Vec<(ObjectId, serde_json::Map<String, serde_json::Value>)>, Vec<LinkCells>, super::cells::Texts),
    Create(ObjectId, Option<model::Anchor>, Vec<serde_json::Map<String, serde_json::Value>>, Vec<LinkCells>),
    Delete(ObjectId, Vec<ObjectId>),
    Move(ObjectId, Vec<ObjectId>, Option<ObjectId>),
    MoveFields(ObjectId, Vec<ObjectId>, usize),
}

/// `values` keyed by field name, re-keyed by field object id; unknown names are dropped.
pub(crate) fn by_field_id(
    names: &std::collections::HashMap<String, ObjectId>,
    values: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    values.iter().filter_map(|(name, value)| names.get(name).map(|id| (id.to_string(), value.clone()))).collect()
}

/// A record's link cells: each `linkToRecord` field written, with the records it names.
pub(crate) type LinkCells = Vec<(ObjectId, Vec<ObjectId>)>;

/// Takes the link cells out of `values` (keyed by field name); see [`LinkFields::split`].
pub(crate) fn split_links(
    index: &Index,
    table_id: i64,
    values: &serde_json::Map<String, serde_json::Value>,
) -> Result<(serde_json::Map<String, serde_json::Value>, LinkCells)> {
    LinkFields::read(index, table_id).split(index, values)
}

/// A table's `linkToRecord` fields (name → field object id), read once for a write of many
/// records.
pub(crate) struct LinkFields(std::collections::HashMap<String, String>);

impl LinkFields {
    pub(crate) fn read(index: &Index, table_id: i64) -> Self {
        Self(
            index
                .fields(table_id)
                .filter(|row| row.field.field_type == "linkToRecord")
                .map(|row| (row.field.name.clone(), row.object.to_string()))
                .collect(),
        )
    }

    /// Takes the link cells out of `values` (keyed by field name). A link field's value lists
    /// the records it links to as row keys, record ids or the `{rowKey, display}` objects
    /// records are read with (one alone is a list of one); `null` names none. An id that names no
    /// live record, or another kind of value, is [`TableFileError::Invalid`].
    pub(crate) fn split(
        &self,
        index: &Index,
        values: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(serde_json::Map<String, serde_json::Value>, LinkCells)> {
        use serde_json::Value;
        let fields = &self.0;
        let mut cells = serde_json::Map::new();
        let mut links = Vec::new();
        for (name, value) in values {
            let Some(field) = fields.get(name) else {
                cells.insert(name.clone(), value.clone());
                continue;
            };
            let target = |item: &Value| -> Result<ObjectId> {
                let key = match item {
                    Value::String(key) => Some(key.clone()),
                    Value::Object(map) => map.get("rowKey").and_then(Value::as_str).map(str::to_owned),
                    Value::Number(number) => match number.as_i64() {
                        Some(id) => Some(
                            index
                                .record(id)
                                .map(|row| row.key.to_string())
                                .ok_or_else(|| TableFileError::invalid(format!("{name}: no record {id} to link to")))?,
                        ),
                        None => None,
                    },
                    _ => None,
                };
                key.map(ObjectId::from_string)
                    .ok_or_else(|| TableFileError::invalid(format!("{name}: a link value lists row keys or record ids, not {item}")))
            };
            let targets = match value {
                Value::Null => Vec::new(),
                Value::Array(items) => items.iter().map(target).collect::<Result<_>>()?,
                single => vec![target(single)?],
            };
            links.push((ObjectId::from_string(field.clone()), targets));
        }
        Ok((cells, links))
    }
}

/// Writes the link cells of `records` (one entry per record, in order), one field at a time.
pub(crate) fn link_records(tx: &mut Tx<'_>, records: &[ObjectId], cells: &[LinkCells]) -> Result<()> {
    let mut by_field: std::collections::BTreeMap<ObjectId, Vec<(ObjectId, Vec<ObjectId>)>> = std::collections::BTreeMap::new();
    for (record, links) in records.iter().zip(cells) {
        for (field, targets) in links {
            by_field.entry(field.clone()).or_default().push((record.clone(), targets.clone()));
        }
    }
    for (field, edits) in by_field {
        model::replace_links_many(tx, &field, &edits)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Integer ids and object ids, read from the index.

/// The object of a live table.
pub(crate) fn table_object(index: &Index, table_id: i64) -> Result<ObjectId> {
    index.table(table_id).map(|row| row.object.clone()).ok_or(TableFileError::NotFound)
}

/// The object of a live field of the table.
pub(crate) fn field_object(index: &Index, table_id: i64, field_id: i64) -> Result<ObjectId> {
    index.field(field_id).filter(|row| row.field.table_id == table_id).map(|row| row.object.clone()).ok_or(TableFileError::NotFound)
}

/// The object of a live view of the table.
pub(crate) fn view_object(index: &Index, table_id: i64, view_id: i64) -> Result<ObjectId> {
    index.view(view_id).filter(|row| row.table == table_id).map(|row| row.object.clone()).ok_or(TableFileError::NotFound)
}

/// The object (its row key) of a live record of the table.
pub(crate) fn record_object(index: &Index, table_id: i64, record_id: i64) -> Result<ObjectId> {
    index.record(record_id).filter(|row| row.table == table_id).map(|row| row.key.clone()).ok_or(TableFileError::NotFound)
}

/// The id of a live table.
pub(crate) fn table_id_of(index: &Index, object: &ObjectId) -> Result<i64> {
    index.table_ids().id(object).filter(|id| index.table(*id).is_some()).ok_or(TableFileError::NotFound)
}

/// The id of a live field.
pub(crate) fn field_id_of(index: &Index, object: &ObjectId) -> Result<i64> {
    index.field_ids().id(object).filter(|id| index.field(*id).is_some()).ok_or(TableFileError::NotFound)
}

/// The id of a live view.
pub(crate) fn view_id_of(index: &Index, object: &ObjectId) -> Result<i64> {
    index.view_ids().id(object).filter(|id| index.view(*id).is_some()).ok_or(TableFileError::NotFound)
}

/// The id of a live record.
pub(crate) fn record_id_of(index: &Index, row_key: &str) -> Result<i64> {
    index.live_record_by_key(row_key).map(|row| row.id).ok_or(TableFileError::NotFound)
}

/// The table's live fields: object id by name.
pub(crate) fn field_objects_by_name(index: &Index, table_id: i64) -> std::collections::HashMap<String, ObjectId> {
    index.fields(table_id).map(|row| (row.field.name.clone(), row.object.clone())).collect()
}

/// The object of any table or field, live or deleted (`None`: no such id).
pub(crate) fn any_object(index: &Index, kind: IdKind, id: i64) -> Option<ObjectId> {
    match kind {
        IdKind::Table => index.table_ids().object(id).cloned(),
        IdKind::Field => index.field_ids().object(id).cloned(),
    }
}
