# Kition Table architecture

How Kition Table is built: its crates and folders, and how the engine, the saved file, the editor
and the headless kit fit together. How to build and test it is in [development.md](development.md).

## Crates and folders

| Path | What |
|---|---|
| `kit.json` | The kit manifest (KHP 202612 and Kition platform fields) |
| `crates/engine/file` | `kition-table-file`: the `.ktable` file (the shared Kition document container), the document's KDM state, the in-memory index derived from it when the document opens (tables, fields, views and records by integer id, derived values, links; never stored), and what the session keeps beside it (record history, origin log, attachment bytes) |
| `crates/engine/api` | `kition-table-api`: the request layer, `handle(file, method, params)` |
| `crates/engine/time` | `kition-time`: millisecond timestamps that build for wasm32, and the time zone dates are read in |
| `crates/engine/arrange` | `kition-table-arrange`: the view model, which records a view shows and in what order (filter, sorts, groups, search), kept up to date edit by edit: the editor's views (extras `gridOpen`, `gridSync`, `gridHits`, `gridSummary`, `gridStats`), the agent's `read` and the picture |
| `crates/engine/ai-field` | `kition-table-ai`: AI fields' prompts and results; the host runs the model (`host/generate`) |
| `crates/formats/import` | `kition-table-import`: CSV, TSV and workbook (XLSX, XLSM, XLS, ODS) import with type inference |
| `crates/view/*` | The picture and the grid: fonts (`fonts`), the grid's layout (`grid`), its display list and rasterizer (`display`), the whole picture (`picture`) |
| `bindings/wasm` | `kition-table-kit`: `TableDocument` (`KitDocument`, engine contract 2, extras) |
| `apps/kition-table` | `kition-table`: the engine served headless over the Kit Protocol, with the object model |
| `web/` | The editor on `@kition/base/editor`: the table editor, its UI primitives, theme and strings (`web/locales/<locale>/`) |
| `model/schema.json` | The document's KDM schema |
| `agent/` | The agent guide, the command list and the check catalogue |
| `cases/`, `features.yaml`, `conformance/` | The feature catalogue, its test cases, and one fixture per check code |
| `docs/` | The writing format, gaps and roadmap; the engine commands in `docs/features/` |

## How it fits together

- **One engine.** The engine is Rust. It implements the Kition SDK's `KitDocument` contract on the
  SDK's Kit Data Model (a plain object store with an ordered change log): a `.ktable` file holds
  the document's content (`content.json`; no history), and the session works it out into an index
  in memory when the document opens; the session keeps its change log, and the host stores the
  KDM state's snapshot and a snapshot per checkpoint. `bindings/wasm` keeps passing
  `kition_kit::testing::check_contract`; the contract and the platform are the Kition SDK's, and
  change there, not here.
- **The saved file.** A saved `.ktable` holds the table's content, not its history (the Kition SDK's
  data model, 7.3 and 7.4): it is the Kition document container (`KitModel` M25 to M27), a ZIP of
  `mimetype` (`application/vnd.kition.table+zip`), `meta.json` and `content.json`
  (`KdmState::content_snapshot`), with no change log, origin log, record history or deleted
  object; a document whose attachment bytes the session holds is saved as a package, the bytes
  under `assets/<sha256>` (`save` writes `TableFile::content_bytes`). What `content.json` holds,
  value by value, is in [format.md](format.md). The session keeps its change log; the host stores the
  snapshot and its checkpoints, and a record's history before the session is told between
  consecutive checkpoints. Only files of schema version 1 are read.
- **In the page.** The editor (`web/`) is built on the SDK's `@kition/base/editor`. The engine runs
  as WebAssembly in a Web Worker; hosts embed the editor in a sandboxed frame over the Kit UI
  protocol, and name a table or dashboard to open with a view (`document.view` when the editor
  opens, `document/reveal` after): `{ "path": "tables/<id>" }` or `{ "path": "dashboards/<id>" }`.
  The editor talks to its host only over that protocol and to the engine only through engine
  commands and extras. Its controls come from `@kition/tessera`; its theme and strings are this
  repository's (`web/src/styles`, `web/locales`).
- **Dates.** A time is stored as an instant. The page gives the engine its time zone (`zone` of
  `gridOpen` and `gridAxes`): the grid shows an instant there, and a filter by day finds it on the day
  shown. A picture shows UTC, and the filter's days are UTC's for it and for an agent's read, which
  answers a time as it is stored. A day written without a time zone is the same day everywhere.
- **Headless.** `kition-table` speaks the Kit Protocol of the
  [Kit Harness Protocol (KHP)](https://github.com/kitharness/kitharness); `kition mcp`, the Kition SDK's
  command line, serves it to agents.
- **Offline.** The engine never reaches the network and calls no model: AI fields build their
  prompts and apply results in the engine, and the model call is the host's (`host/generate`);
  buttons that run host features ask the host (`host/action`). Without those capabilities the
  editor hides the controls.

### Ordered editing

The editor negotiates `live-editing` with a host that offers KDM state storage and ordered
submission. The SDK's document macro serves start, export, receive, accept and batch object
inspection through Table's KDM state port. The host sends one ordered batch at a time, supplies
blobs before receiving it, and acknowledges the exact submitted bytes. Personal undo and redo
are edits on the same line. A matching file and snapshot reopen on the saved version.

The grid projects durable objects into local SQL row numbers. The editor resolves those numbers
before it sends a lease or selection. Table uses the protocol's container/object lock class.
In the following table, `page(P)` is the JSON string `{"type":"page","page":"P"}`, and
`object(P,I)` is `{"type":"object","page":"P","id":"I"}`. T, R, F and V are table, record,
field and view UUIDs.

| Operation | Requested scopes | Duration |
| --- | --- | --- |
| Edit an ordinary cell | `object(T,cell:R:F)`, `object(R,record-cell:R:F)`, `object(F,field-cell:R:F)` | From entry until commit or cancellation. A transaction takes every affected cell before writing. |
| Edit long text | None for character edits in `CellText.text` | Text edits follow the ordered text rules. |
| Add or copy a record | None | New records receive fresh IDs. |
| Delete a record | `page(R)` and `object(T,R)` | Through the delete. |
| Change or delete a field definition | `page(F)` and `object(T,F)` | Through the change. |
| Add, duplicate or move a field | `object(T,field-order:T)` | Through the write to `Table.fields`. |
| Configure a view, including sorting, grouping, hiding fields or setting widths | `object(T,V)` | Through the view write. |
| Manually reorder records | `object(T,record-order:T)` | Through the write to `Table.records`. |
| Change or delete the table | `page(T)` | Through the table command. |
| Write an AI field's results | The ordinary cell scopes of each record written | Through the write. |

A cell's three memberships allow a host to exclude its table, record or field independently.
An agent's `ai/run` step takes the scopes of the same operation, planned by the same code, before
the step and until it ends; reads take none. Several scopes travel to the SDK's agent hook as one
JSON array, which the editor's lease store requests one by one and checks against other sessions'
leases with the container/object rule. A held scope refuses the step before anything is written,
and the person is told the holder's name in the holder's colour.
Moving a record leaves its identity intact. A view sort and filter only change the arrangement,
so an editor keeps its cell grant. Table emits no axis moves. Hosts relay peer selection and
caret data and lease holder names and colours. The SDK overlay uses grid geometry for peer marks
and history authors. The document, export and thumbnail engines never receive the marks.

A first edit of an empty long-text cell gives it a text object identified by the record and
field. Two first writers therefore insert into the same text. Allocation and typing commit
together, with allocation outside personal undo. An editor finishing a draft after a remote
edit supplies the text it started from so intervening characters survive.

A remote arrangement change follows the selected record and field IDs. Removing the edited
cell from the view closes its editor, discards its draft and reports the removal. Record cards
and the detail drawer expose their visible records and fields to the same SDK overlay.
Coordinated view controls read the current configuration under the grant before writing.

An ordered checkpoint is the document's content in document order, packed with the attachment
bytes its records name that the session holds. Attachment names and MIME types come from the agreed attachment
values. A local upload waiting for a cell assignment has no effect on checkpoint bytes.

### Attachments

An attachment is an asset the host keeps (Kit UI protocol section 7k, `asset.put` and
`asset.get`): the editor puts a file's bytes in the host's store, and the commands and the editor
see the attachment as `{ url: "kition-asset:<sha256>", name, mimeType, sizeBytes, sha256 }`. The
file and its checkpoints hold only the shared asset reference (`{ "asset": "kition-asset:<sha256>",
"mime", "name", "size" }`, `KitModel` M30). Every add path (the cell's add button, drop and paste, the record
drawer, a table from files, an AI image field's results) goes through the data
source (`web/src/assets.ts`); every view reads the bytes back through `TableAssetScope` and
`attachments.read`. A host without these services takes no attachment: adding one is refused
with a notice, and an AI image field does not run. The engine never reads an asset's bytes, so
headless pictures (`file.render`, the grid raster) draw no picture for an asset attachment.
