# Kition Table architecture

How Kition Table is built: its crates and folders, and how the engine, the saved file, the editor
and the headless kit fit together. How to build and test it is in [development.md](development.md).

## Crates and folders

| Path | What |
|---|---|
| `kit.json` | The kit manifest (KHP 1.0 and Kition platform fields) |
| `crates/engine/file` | `kition-table-file`: the `.ktable` file, SQLite holding the document's KDM replica and its relational projection (derived values, history, blobs, dashboards) |
| `crates/engine/api` | `kition-table-api`: the request layer, `handle(file, method, params)` |
| `crates/engine/time` | `kition-time`: millisecond timestamps that build for wasm32 |
| `crates/engine/arrange` | `kition-table-arrange`: the view model, which records a view shows and in what order (filter, sorts, groups, search), kept up to date edit by edit: the editor's views (extras `gridOpen`, `gridSync`, `gridHits`, `gridSummary`, `gridStats`), the agent's `read` and the picture |
| `crates/engine/ai-field` | `kition-table-ai`: AI fields' prompts and results; the host runs the model (`host/generate`) |
| `crates/formats/import` | `kition-table-import`: CSV, TSV and XLSX import with type inference |
| `crates/view/*` | The picture and the grid: fonts (`fonts`), the grid's layout (`grid`), its display list and rasterizer (`display`), the whole picture (`picture`) |
| `bindings/wasm` | `kition-table-kit`: `TableDocument` (`KitDocument`, engine contract 2, extras) |
| `apps/kition-table` | `kition-table`: the engine served headless over the Kit Protocol, with the object model |
| `web/` | The editor on `@kition/sdk/editor`: the table editor, its UI primitives, theme, strings (`web/locales/<locale>/`) and starter templates |
| `model/schema.json` | The document's KDM schema |
| `agent/` | The agent guide, the command list and the check catalogue |
| `cases/`, `features.yaml`, `conformance/` | The feature catalogue, its test cases, and one fixture per check code |
| `docs/` | The writing format, gaps and roadmap; the engine commands in `docs/features/` |

## How it fits together

- **One engine.** The engine is Rust. It implements the Kition SDK's `KitDocument` contract on the
  SDK's Kit Data Model (a plain object store with an ordered change log): a `.ktable` file holds
  the document's content (`content.json`, DEFLATE-compressed, in the `kition_kdm` row; no history)
  and a relational projection of it in SQLite; the session keeps its change log, and the host
  stores the replica's snapshot and a snapshot per checkpoint. `bindings/wasm` keeps passing
  `kition_kit::testing::check_contract`; the contract and the platform are the Kition SDK's, and
  change there, not here.
- **The saved file.** A saved `.ktable` holds the table's content, not its history (the Kition SDK's
  data model, 7.3 and 7.4): its `kition_kdm` row holds `content.json`
  (`Replica::content_snapshot`) DEFLATE-compressed at a fixed level, beside the relational
  projection (`save` writes `TableFile::content_bytes`), with no change rows, origin log, record
  history, deleted rows or free pages. The session keeps its change log; the host stores the
  snapshot and its checkpoints, and a record's history before the session is told between
  consecutive checkpoints. Only files of schema version 1 are read.
- **In the page.** The editor (`web/`) is built on the SDK's `@kition/sdk/editor`. The engine runs
  as WebAssembly in a Web Worker; hosts embed the editor in a sandboxed frame over the Kit UI
  protocol, and name a table or dashboard to open with a view (`document.view` when the editor
  opens, `document/reveal` after): `{ "path": "tables/<id>" }` or `{ "path": "dashboards/<id>" }`.
  The editor talks to its host only over that protocol and to the engine only through engine
  commands and extras. Its controls come from `@kition/tessera`; its theme and strings are this
  repository's (`web/src/styles`, `web/locales`).
- **Headless.** `kition-table` speaks the Kit Protocol of the
  [Kit Harness Protocol (KHP)](https://github.com/kitharness/kitharness); `kition mcp`, the Kition SDK's
  command line, serves it to agents.
- **Offline.** The engine never reaches the network and calls no model: AI fields build their
  prompts and apply results in the engine, and the model call is the host's (`host/generate`);
  buttons that run host features ask the host (`host/action`). Without those capabilities the
  editor hides the controls.
