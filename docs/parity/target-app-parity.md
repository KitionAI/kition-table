# Target-app parity

`features.yaml` names no target application for Kition Table's features, so parity is not
measured. Each feature records its status against what the feature promises.

| Feature | Priority | Status | Target | Difference |
| --- | --- | --- | --- | --- |
| `table.agent.observe` An agent reads the records and answers in the file | P0 | has | — | — |
| `table.agent.act` An agent adds records by field name | P0 | has | — | — |
| `table.agent.recover` An agent fixes what the check reports | P0 | has | — | — |
| `table.agent.context` No agent call depends on or leaves behind what the picture shows; previews draw a named table or view | P0 | has | — | — |
| `table.agent.ids` One id space for tables, fields, views and records that survives reopening; receipts name them | P0 | partial | — | See [gaps.md](../gaps.md) |
| `table.agent.premises` Writes hold their addressed cells, properties, settings and insertion gaps | P0 | partial | — | See [gaps.md](../gaps.md) |
| `table.agent.receipts` Receipts state identical shifts and assignments once and count what they leave out | P0 | has | — | — |
| `table.agent.conversation` An agent builds and refines a view over a conversation | P1 | has | — | — |
| `table.agent.environment` Offline editing tasks use the table model's words and value domains | P1 | partial | — | See [gaps.md](../gaps.md) |
| `table.collab.kdm-state` A shared table opens from its KDM state (engine contract 2) | P1 | has | — | — |
| `table.platform.document-identity` A host reads the document id a .ktable carries and forks a copied table into a new document with no history (file.identity, file.fork; Kit Process Protocol 5.6) | P1 | has | — | — |
| `table.collab.merge-inside` A select's options, a long text and an AI prompt are edited inside (objects and texts), and travel to another KDM state as such; view configs name fields by id and keep no search (schema version 1) | P0 | has | — | — |
| `table.file.content-only` A saved .ktable holds the table's content, not its history (content.json, the KDM content encoding, DEFLATE-compressed in the kition_kdm row; no version, change log, record history, deleted rows or free pages) | P0 | has | — | — |
| `table.collab.drafts` The engine merges and compares drafts, restores a checkpoint's state, answers receipts and the object model itself (engine contract 2, rule K3a) | P1 | has | — | — |
| `table.collab.live` Two or more people edit one table at the same time, live | P1 | partial | — | See [gaps.md](../gaps.md) |
| `table.editor.toolbar` The grid toolbar (add record, fields, filter, sort, group, row height, freeze, search), in one row with the views | P1 | has | — | — |
| `table.records` Records: list, create, update, delete, copy in bulk, and their history | P0 | has | — | — |
| `table.records.history-kept` A record's history survives closing the document: told between the host's checkpoints (their snapshots), each stretch at its checkpoint's time and by its author (nothing stored in the file) | P1 | partial | — | See [gaps.md](../gaps.md) |
| `table.schema` Tables and fields: create, update, delete, duplicate, link candidates | P0 | has | — | See [gaps.md](../gaps.md) |
| `table.views` Views: filters, sorts, groups, field visibility and widths | P0 | has | — | See [gaps.md](../gaps.md) |
| `table.views.arrangement` One arrangement of a view's records in the engine (filter, sorts, groups, search), kept up to date edit by edit, for the editor's views, the agent's read and the picture | P0 | has | — | — |
| `table.links` Links between records | P0 | has | — | See [gaps.md](../gaps.md) |
| `table.import-export` Import CSV and spreadsheets; export CSV and Markdown | P1 | has | — | See [gaps.md](../gaps.md) |
| `table.from-files` A table from files: one record a file, with a design and AI fields made from what the person asked for | P0 | has | — | See [gaps.md](../gaps.md) |
| `table.dashboards` Dashboards and record previews | P1 | has | — | — |
| `table.picture` The document's picture: what the editor shows (tables, views, typed cells, dashboards), for renders, thumbnails and previews | P1 | has | — | — |
| `table.outline` The document's outline: the file's tables and dashboards as a host lists them under the file and opens the file at each | P1 | has | — | — |
| `table.attachments` Attachments stored in the file | P1 | has | — | — |
| `table.ai-fields` AI fields: prepare a request and apply its answer to cells | P1 | partial | — | See [gaps.md](../gaps.md) |
| `table.history` Undo, redo, transactions and the change feed | P1 | partial | — | See [gaps.md](../gaps.md) |
| `table.editor.display-modes` The editor in Focus (an editor without frame tabs offers only Focus); Focus shows the records alone | P1 | has | — | — |
| `table.editor.grid` The editor's grid is a display list: Rust arranges, lays out and draws it in bands, the page plays them, and the picture rasterizes the same list | P1 | has | — | — |

| Priority | has | partial | missing |
| --- | ---: | ---: | ---: |
| P0 | 13 | 2 | 0 |
| P1 | 12 | 5 | 0 |
