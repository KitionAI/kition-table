# Gaps

Every known shortfall of Kition Table, from the feature catalogue: features that are not yet `has`,
then the differences recorded on features that work. Update the feature in `features.yaml` when a
change closes a gap, then this list. The comparison with the target application is in
[parity/target-app-parity.md](parity/target-app-parity.md); the order of work is in [roadmap.md](roadmap.md).

## Features not done

- `table.agent.ids` (P0, partial): One id space for tables, fields, views and records that survives reopening; receipts name them. Reads retain local integer addresses and expose stable tool_id UUIDs.
- `table.agent.premises` (P0, partial): Writes hold their addressed cells, properties, settings and insertion gaps. Large derived-map preimages can conservatively refuse unrelated same-server structural edits. Whole-object source fallbacks remain for destructive operations.
- `table.agent.environment` (P1, partial): Offline editing tasks use the table model's words and value domains. A hand-made raw Record create needs its read-only createdAt, and replaying a creation receipt by hand mints fresh UUIDs and drops required empty strings; untyped cell values limit generation.
- `table.collab.live` (P1, partial): Two or more people edit one table at the same time, live. The KDM does not merge concurrent edits, so two people cannot edit one table at the same time. Replicas of one document take each other's changes in order, and an imported change reaches the table editor through the data source.
- `table.records.history-kept` (P1, partial): A record's history survives closing the document: told between the host's checkpoints (their snapshots), each stretch at its checkpoint's time and by its author (nothing stored in the file). Across sessions a record's history is told only between the host's checkpoints (Kition records one with each save), so several changes between two saves show as one, by the later checkpoint's author and at its time, not each change's; what changed after the newest checkpoint before the session (a replica write without one) shows with no author or time; a host that keeps the replica without checkpoints shows the session's history only (the panel says so); only the newest 10 checkpoints are read, each the whole document's snapshot sent to the engine as base64, so on very large tables (tests/historyCost.mjs, printed by tests/perf.mjs on 100,000 x 50) the panel falls back to the session's history when the request cannot be made. Inside a session every change keeps its author and time.
- `table.ai-fields` (P1, partial): AI fields: prepare a request and apply its answer to cells. The engine has these commands; no case yet shows the area working end to end in the editor and surviving save and reopen.
- `table.history` (P1, partial): Undo, redo, transactions and the change feed. The engine has these commands; no case yet shows the area working end to end in the editor and surviving save and reopen.

## Differences on working features

- `table.schema`: table.delete and field.linkCandidates are covered by the command tests, not by the round trip in bindings/wasm/src/round_trip_tests.rs.
- `table.views`: tableView.delete is covered by the command tests, not by the round trip in bindings/wasm/src/round_trip_tests.rs.
- `table.links`: recordLink.delete is covered by the command tests, not by the round trip in bindings/wasm/src/round_trip_tests.rs.
- `table.import-export`: file.exportMarkdown and file.previewImport are covered by the command tests, not by the round trip in bindings/wasm/src/round_trip_tests.rs.
- `table.from-files`: The model is scripted in every test; in the browser flow the host runs no models, so the dialog is tested with the plain design and no AI fill. The files' blobs stay in the file after a failed or canceled run, and after Undo: the engine stores blobs outside the document and cannot release one.

## Known engine gaps

Found by reading the write handlers; not fixed yet:

- Link values written through `values`, `edit.transact`, `file.importCsv` and `file.runImport` accept a record
  of any table, where `recordLink.replace` requires the target table.
- `table.set` with `primary_field_id` skips the cycle check that `field.set` with
  `is_primary` runs.
- A type change away from `formula` keeps `readonly`; `required` on a computed field blocks every
  create.
- Option ids resolve deleted rows and other tables' rows.
- `field.duplicate` copies a symmetric partner claim.
- Deleting a field or a table leaves lookups, formulas, partners, view settings and dashboards
  that name it dangling.
- `tableView.set` drops `filter_tree` but keeps sorts and groups; `setField` writes its three
  parts in three commits; `setSorts` and `setGroups`
  answer the request rather than what was stored, and report validation errors as internal.
- Upsert imports write each match from a snapshot taken before the first write; `file.importCsv` and
  `file.runImport` map columns and convert cells differently.
- `ai.apply` writes into a field of any type with an `ai_config`, reports a dropped computed write
  as done, and hashes the stored config rather than the one run.
- `attachment.add` answers the first stored MIME type and name of identical bytes.
- `record.add` ignores `order`.
- A delete holds every field of what it removes, so an outside edit of a cell of a record about
  to be deleted refuses the delete.

## Catalogue coverage

The catalogue has 32 features (25 `has`, 7 `partial`), and each of the engine's 58 commands
(`agent/commands.json`) is claimed by one of them.
