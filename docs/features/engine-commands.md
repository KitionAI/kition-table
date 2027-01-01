# Engine commands beyond the request layer

`TableDocument` answers every `kition-table-api` method as the command of the same id (and the
extra `call(method, params)`), each answering `{ "result", "change" }`. This page describes the
engine's own methods: file import, AI fields without the model call, the records changed since a
version, and writes as a host feature (`asOrigin`). `result` is what is described below; `change`
is the `TableChange` the request made (`null` for reads), with its `origin`.

| Method | Reads only | Writes as |
| --- | --- | --- |
| `file.previewImport` | yes | - |
| `file.runImport` | no | the caller: one undo step |
| `ai.prepare` | yes | - |
| `ai.apply` | no | `system:aifield` (Kition's AI field origin): never an undo step |
| `change.list` | yes | - |
| `file.read` | yes | - |
| `preview.show` | yes | - |

Ids are numbers or decimal strings. Errors are the engine's error messages (as the runtime's `400`
answers worded them).

## Schemas for agents

Every command carries its parameters as a KHP `ParameterSchemaSpec` (`KitCommand.schema`, KHP
A5 and A6), so the headless kit lists all of them to agents with typed parameters, and
`agent/commands.json` (beside `kit.json`) holds, per command an agent may call (the commands
`agent.editorOnly` closes are not in it, platform K21), its tool name (A2), its `inputSchema`, and
its `outputSchema` as JSON Schema (section 8 of KHP's `spec/agent.md`). Both
are generated in `bindings/wasm/src/agent.rs`:

- Parameters come from the Rust types the requests deserialize into (`schemars`): the ids from
  the route template in `METHODS` (`tableId`, `viewId`, ...; integers, required), the query
  values the route reads, and the body from `kition-table-api`'s and `kition-table-import`'s
  request types. The bodies a handler reads key by key (`table.set`, `field.set`,
  `tableView.set`, `dashboard.set`) are described by types in `agent.rs` that list exactly
  the keys the handler reads. The AI field methods and `change.list` read loose JSON and are
  written out there. Mutating commands also list `asOrigin`, which agents leave out.
- Answers are `{ result, change }` or, when the command fails, the A18 error
  `{ error: { code, message, index?, retryable? } }`. The output schema requires none of the
  three, so it accepts both. `change` is `TableChange` (its own type) with `documentId` and
  `origin`, or `null`; `result` describes the top-level shape of the route's answer.

`bindings/wasm/src/commands.json` is the complete catalogue: every command the engine publishes,
the agent's and the editor's, keyed by id, with its title, description, `mutates`, `agent`
(whether an agent may call it), `params` (the parameter schema, each node in JSON Schema terms,
`required: true` on the parameters a call must give) and `output` (its answer as JSON Schema).
The vocabulary check (kition-base `tools/vocabulary.mjs`) reads it; it is not shipped to agents.

Both files are checked by tests; after changing a command or a request type, run
`KITION_TABLE_WRITE_COMMANDS=1 cargo test -p kition-table-kit -- shipped_commands_file committed_catalogue`. The tests in
`bindings/wasm/src/agent_tests.rs` run every command on a real document and validate its params,
its answer, and its error results against the schemas.

## `file.previewImport`

Params: the preview request of the import contract `web/src/editor/contracts/data-import.schema.json` (`source?`, `sheet?`) with the file in
the params instead of a multipart upload or a workspace read:

```json
{ "fileName": "people.csv", "content": "<base64 of the bytes>", "sheet": "", "source": { "kind": "workspace", "workspacePath": "data/people.csv" } }
```

`source` is optional: with `kind: "workspace"` the preview names that workspace path (the host
read the bytes); otherwise it is an upload named by `fileName`. CSV and TSV are UTF-8, or UTF-16 with its
mark, GB18030 or Windows-1252, which a warning names; a workbook (XLSX, XLSM, XLS, ODS) is read
with its sheets; at most 100 MB.

Answer: `DataImportPreviewResponse`:

```json
{
  "importToken": "sha256:<hex of the bytes' SHA-256>",
  "source": { "kind": "upload", "uploadName": "people.csv" },
  "filename": "people.csv", "format": "csv", "encoding": "utf-8", "delimiter": ",",
  "rowCount": 2, "fieldCount": 2,
  "fields": [{ "index": 0, "title": "Name", "kind": "text", "nullable": false, "sampleValues": ["Ada", "Grace"] }],
  "sampleRows": [["Ada", 10]], "warnings": [], "sheets": []
}
```

`selectedSheet` and `sheets` describe a workbook. A selected sheet too large to read, in a
workbook that has others, comes without fields and with the warning `sheet_too_large`; an empty one,
when another sheet holds something, with `sheet_empty`. A run of either is refused with that message.
`unreadSheets` (`[{ "name", "message" }]`) says of every sheet that is too large to read why it cannot
be imported, whichever is selected; it is left out when all can be.
`expiresAt` is left out: the kit keeps no previews.

## `file.runImport`

Params: `DataImportExecuteRequest` with the file again:

```json
{
  "fileName": "people.csv", "content": "<base64>", "sheet": "<the preview's selectedSheet>",
  "target": { "kind": "existingTable", "tableId": 3 },
  "writeMode": "append", "schemaMode": "auto",
  "uniqueBy": ["Name"], "fieldOverrides": [{ "index": 1, "title": "Points", "kind": "number" }],
  "importToken": "sha256:…"
}
```

- `target.kind`: `existingTable` (`tableId`), `newTable` (`tableTitle`), or `newDocument`
  (`tableTitle`; a new table in the open document, its `path` unused: the kit holds one
  document). `documentId` is not checked.
- `writeMode`: `append`, `replace` (the table's records are deleted first), or `upsert`
  (`uniqueBy` field titles or names; rows without a key are skipped). An upsert writes the cells a
  row has and leaves the record's others, also those an earlier row of the file wrote. A key first
  seen in the file creates one record. Later rows with that key update it. Each field in the key
  is compared separately, as is each choice in a multi-select field. A multi-select key with no
  choices (for example, a cell containing only commas) counts as missing.
- A checkbox field reads `true`, `yes`, `y`, `1`, `x`, `on`, `checked`, a check mark or a ticked box as
  checked, and `false`, `no`, `n`, `0`, `off`, `unchecked`, a cross mark or an empty box as unchecked,
  in either case, and the Chinese words for yes and no. A cell that says neither is left out, and the
  answer has a warning `checkbox_unread` for its column (`column`, from 1) that counts such cells.
- `schemaMode`: what becomes of the table's fields.
  - `preserve`: they stay, and a column no field has the title of becomes a new field.
  - `replace`: the file's columns become the table's fields, in order (a field past them is deleted,
    the primary one stays), and the table's records are deleted, whatever `writeMode` is.
  - `auto`: in a table that has records, `preserve`: an append or an upsert keeps its fields and its
    records. In a table still in the shape a new document starts with (Title, Status, Notes) that has
    none, `replace`. A record whose cells are all empty counts as none, so the ten a blank table
    starts with do not stand in the way. The engine looks as it writes. With `writeMode: replace`,
    which deletes the records anyway, a table in that shape takes the file's columns; any other
    table keeps its fields.
- `importToken` is optional; when given it must be the one the preview of these bytes answered,
  for a workbook the preview of this `sheet` (its token is of the sheet too). `idempotencyKey`
  is accepted and unused.

Answer: `DataImportResult`, synchronously (no job):

```json
{ "documentId": 1, "tableId": 3, "path": "Tasks.ktable", "rowsTotal": 2, "rowsCreated": 2, "rowsUpdated": 0, "rowsSkipped": 0, "fieldsCreated": 0, "fieldsUpdated": 0, "warnings": [] }
```

One `file.runImport` is one engine request and one undo step: undo takes the whole import back, the
records `replace` deleted and the fields it changed included. New records are written 500 per write.
An import that fails leaves the document as it was.

## `ai.prepare`

Params: the `.../ai/run` routes' body with their path ids:

```json
{ "tableId": 1, "fieldId": 4, "recordId": 7 }
{ "tableId": 1, "fieldId": 4, "recordIds": [7, 8], "limit": 100, "action": "customize", "config": { "kind": "customize", "prompt": "…" } }
```

`recordId` runs one cell; otherwise `recordIds` (or `recordIds`) are the batch: distinct positive
ids, at most `limit` and 100. `action` and `config` carry a per-record prompt; they must match the
field's configured action. `scope`, `force`, and `runtimeModel` are accepted and unused, as the
runtime left them.

Answer:

```json
{
  "fieldId": 4,
  "output": "text",
  "model": "<the field's aiConfig.runtimeModel, when set>",
  "requests": [{
    "recordId": 7,
    "messages": [{ "role": "user", "parts": [
      { "type": "text", "text": "You are filling a single cell…" },
      { "type": "image", "hash": "<sha256 of a blob held in the file>", "mime": "image/png" },
      { "type": "image", "url": "https://…", "mime": "image/jpeg" }
    ] }],
    "options": { "count": 3, "size": "1024x1024", "width": 1024, "height": 1024, "quality": "low", "useCase": "inlineIllustration" }
  }],
  "skipped": [{ "recordId": 8, "reason": "Source field is empty" }]
}
```

`output` is `image` for `imageGeneration` and `imageCustomization` fields; `options` comes
with image requests only. The source cell's images (at most four) are blobs held in the file
(read them with `attachment.get`) or `data:`/`http(s):` URLs. A batch skips the records that
cannot run; one cell that cannot run is an error.

## `ai.apply`

Params:

```json
{
  "tableId": 1, "fieldId": 4, "recordId": 7,
  "results": [{ "recordId": 7, "text": "…" }, { "recordId": 8, "images": [{ "mime": "image/png", "content": "<base64>" }] }, { "recordId": 9, "error": "…" }]
}
```

A result carries `text` (text fields), `image` or `images` (image fields; stored as blobs held in
the file), or `error`. `action` and `config` are as for `ai.prepare`.

Answer, with `recordId` (one cell): `RunDataAIFieldCellResponse`, `{ record, field, state }`; a
failed result is an error. Without it: `RunDataAIFieldBatchResponse`:

```json
{ "items": [{ "record": { … }, "state": { … } }], "field": { … }, "accepted": 2, "completed": 1, "failed": 1, "errors": [{ "recordId": 9, "message": "…" }], "limit": 100 }
```

`state` is `{ status: "done", sourceHash, configHash, modelId: 0, updatedAt, error: "" }`.

## `file.read`

The records of one table, or of one view, a page at a time (KHP A24a, A25): what `inspect()` lists
of each table's first records, for the rest. Params: `{ "tableId" | "viewId", "limit"?: 50,
"cursor"? }`. A table's records come in order; a view's are the ones its filter keeps, in its order
(groups, then sorts), as the editor shows them; a filter by day reads the days of times in UTC (the
editor in the person's time zone), and a time is answered as it is stored. `limit` is 1 to 200; `cursor` is the `next` cursor
of a previous answer (the number of records before the page, as a string).

Answer: `{ "tableId", "viewId"?, "columns", "rows", "from", "to", "total", "next"? }`. `columns` are
the field names (the keys of `values` in `record.add` and `record.set`); each row is `{ id,
cells }`, the record id and one value per column (`null` when empty), a link's records as `{ id,
display }` by record id, text over 200 characters cut and ending in `…`. `from` and `to` count the
listed records from 1 among `total`; `next` is the step that lists the records after them
(`{ "command": "file.read", "params": { …, "cursor" } }`), absent after the last.

`inspect()` answers each table as `{ id, name, title, label, primaryField, recordCount, fields,
views, records }` (`records` as `file.read` answers it, at most 20 a table and 100 in all), and the
dashboards as `{ id, title, label, widgets, sourceTable? }`. Hosts that relay `inspect()` over the
Kit Protocol leave out every `title` key, so `label` carries each title to agents.

## `file.outline`

The document's outline, and the manifest's `outline.command` (Kition platform K24): the parts of
the file a host lists under it and opens the file at. It takes no parameters, reads only, and like
`file.export` answers at the top level, not as `{ "result", "change" }`, since the host reads
`items` there: the tables, then the dashboards, each in the document's order, as
`{ "id", "title", "kind", "view" }`. `kind` is `table` or `dashboard`; a table without a title goes
by its name; `view` is the place as the editor takes it in `document.view` and `document/reveal`
(`{ "path": "tables/<id>" }`, `{ "path": "dashboards/<id>" }`, `web/src/shown.ts`). A host needs
nothing else to list a table file's parts: it does not read `table.list` or
`dashboard.list` for that.

## `file.inspect`, `file.properties`, `file.import`

The commands every kit answers with the same id and parameters (KitCommon 1.0, section 3,
`bindings/wasm/src/common.rs`). `file.inspect` takes no parameters and answers what `inspect()`
answers (above), at the top level, with `canUndo`, `canRedo` and `readOnly`. `file.properties`
answers the file's facts as `{ "facts": [{ "label", "value" }], "metadata": {} }`: how many tables,
fields, records, views and dashboards it holds; a table file has no metadata a person may change,
so `set` takes only an empty object. Both read only. `file.import` takes `path`, a typed file (KHP
A28: a host lends it, by its handle or its path), and `title?`, `sheet?`: it brings a CSV, TSV or
workbook (XLSX, XLSM, XLS, ODS) file into the document as a new table, the fields' types read from the file,
through `file.runImport`, and answers what it answers. A lent path names its format by its
extension; a handle's bytes do (an OLE compound file is XLS; a ZIP whose first entry is the OpenDocument
spreadsheet `mimetype` is ODS, any other ZIP XLSX; a first line with tabs and no commas, TSV; else
CSV).
The headless kit keeps it from agents, as it does every command with a file parameter.

## `file.render`

The agent's preview (KHP A39), and the manifest's `agent.render` (Kition platform K21): the
document's picture, what `render` draws, as PNG. Like `file.export` it answers at the top
level, not as `{ "result", "change" }`, since the kits server reads `png` there. The picture is
what the editor shows (`crates/view/picture`): the tab bar (the tables and dashboards), the shown
table's view bar (its views, and what the shown view filters, sorts and groups by), then the view:
a grid in the editor's geometry (each field's type icon and title, the values drawn by type: choice
chips in their tones, checkboxes, rating stars, links, people, dates in the field's format, group
header rows, add rows), laid out by `crates/view/grid` as a display list and rasterized by
`crates/view/display`; a kanban board, a gallery or a calendar list; or a dashboard's widgets
(numbers, bar, line and pie charts, tables). Text is drawn in the faces the kit's
`resources.lock.json` lists, each asked of the host once text needs it (Inter, Droid Sans Fallback,
Nanum Gothic and Noto Color Emoji; see [development.md](../development.md#fonts)); a character none of
them covers is a box. The headless executable waits for a face the picture needs; when the machine
has not got it and cannot fetch it, the command is refused, and the answer names the file.

Params: `{ "target"?, "scale"?: 1, "maxSize"?: 4096 }`. `target` is a diagnostic's target
as `table_check` answered it, or a part: `path` `tables/<id>` (the table as the editor opens it),
`tables/<id>/views/<id>` (a view, the records it shows), `tables/<id>/fields/<id>`,
`tables/<id>/records/<id>` or `tables/<id>/records/<id>/fields/<id>` (every field and record of the
table, in order, the field, record or cell outlined and the picture framed around it), or
`dashboards/<id>`; or `sheet`, a table's title, without `path`; with `rows: [from, to]`, only the
records at those positions (counted from 1, as the grid numbers them; the footer says
`3–5 of 12 records`); or `slide` alone, the table at that position (counted from 1), a host's part
preview. Without `target`, what `preview.show` picked. `scale` is above 0 and up to 2;
the picture shrinks so its longer side is at most `maxSize` (1 to 4096).

Answer: `{ "png": "<base64>", "mimeType": "image/png", "pixelWidth", "pixelHeight", "scale", "tableId",
"viewId" }`. An unknown table, view, field, record, or dashboard, or rows outside the records
shown, is a `not found` error. `conformance/expected/` holds the expected previews of
`conformance/basic.ktable` (`bindings/wasm/tests/preview.rs`, and through the headless kit with
the fonts the kit brings, `apps/kition-table/tests/render.rs`).

## `preview.show`

Picks what the document's picture shows: `{ "tableId"?, "viewId"?, "dashboardId"? }`, a table with
its first view, a view (its table is shown), or a dashboard; `{}` shows what the editor opens (the
first table's first view). It changes no data and is not saved.

Answer: `{ "tableId", "table", "viewId", "view", "viewKind", "dashboardId", "records" }` (for a
dashboard, `dashboardId` and `dashboard`). An unknown table, view or dashboard is a `not found`
error.

## `change.list`

Params: `{ "version": "<base64 of a version the engine answered>" }`; `""` means from the start.

Answer:

```json
{
  "version": "<base64 of the current version>",
  "created": [{ "tableId": 1, "recordId": 7, "origin": "person:kit" }],
  "updated": [{ "tableId": 1, "recordId": 7, "fieldIds": [3], "origin": "system:workflow" }],
  "deleted": [{ "tableId": 1, "recordId": 8, "origin": "agent:turn-1" }]
}
```

Each write since the version is reported with its origin: `person:<principal>` (the editor's
person is `person:kit`), `agent:<principal>`, `extension:<principal>`,
`import:sync` (a co-editor's changes), or `system:<name>` (`system:aifield`,
`system:create`, a host feature's `asOrigin`). A record created and then updated is listed in
both, in write order; repeated updates by one origin are merged. A link edit updates the linking
record in the link field. Writes older than the last 1,000 the file remembers are reported as
`system:unknown`. A version the document never reached is an error.

## `asOrigin`

Any mutating command takes `"asOrigin": "system:<name>"` (`<name>`: letters, digits,
`-`, `_`, `.`, at most 64): the request writes as that `system` origin, never an undo step, so
the person's undo does not revert it and `change.list` reports it. Any other origin is refused,
and so is `asOrigin` on `history.undo` and `history.redo`. Host features (workflows) write this way.

## Comments: `comment.list`, `comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`, `comment.move`, `comment.delete`

The shared comment commands of the Kition SDK (`kition_kit::comments`: `thread:…` and `comment:…`
ids, `{ id }` answers, a comment written as its caller and dated now), on the shared
`CommentThread` and `Comment` objects beside the tables (`model/schema.json`). They answer as the
SDK's commands do, not `{ "result", "change" }`. A write is one transaction of its caller, one undo
step of theirs, and is saved in the file. A person who may only comment (a read-only session with
comments, `collaboration.comments` in `kit.json`) runs the writes. An agent runs all seven, in the
same form: it moves and deletes any thread or comment where it may edit the table, only its own where
it may only comment, changes the words of its own comments alone, and gives no `author`, `name` or
`created` (a comment is written as its caller and dated then).

The anchor (`kdm.CommentAnchor`) names records and fields of one table by the ids `table_inspect`
reads:

| Place | Anchor |
| --- | --- |
| A cell, or cells of one field | `{ ids: ["record:…", …], field: "field:…" }` |
| A range over several fields | `{ ids: ["record:…", …, "field:…", …] }`: the records, then the fields |
| Whole records | `{ ids: ["record:…", …] }` |
| Whole fields | `{ ids: ["field:…", …] }` |

`page` is the table (`table:…`), filled in from the records and fields; `quote` the words of the
cell's text selected when the thread was made (one record and `field` only: the thread is on the
cell and carries them); `label` a short name of the place (`Notes · Book the venue`,
`Status–Notes · 3 records`). At most 500 records and fields. `comment.list` gives each anchor back as
it was written, and `orphaned: true` on a thread whose table is gone, whose records are all gone,
or whose fields are all gone; the thread stays, and undo of the delete brings its place back.

In the editor a thread is marked at the top-right corner of its first cell (a field's header for
whole fields), its cells framed; pressing the mark shows the thread beside its cells. New Comment
(the comments panel's New, Cmd/Ctrl+Alt+M, the record's and the column's context menu) is on the
selected cells, records or fields; with only the active cell, on that cell; in a table just opened,
on the first record's first cell, which is selected then.
