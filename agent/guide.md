# Table kit

The Table kit opens, edits and checks table files (`.ktable`). A file holds tables with typed
fields (text, long text, number, rating, select, date, checkbox, URL, attachment, link, lookup,
rollup, formula, AI …), their records, views (grid, kanban, gallery, calendar) with filters,
sorts, groups and column settings, and dashboards.

<!-- agent-start -->
## Start here

One rule: every object has one id, `<type>:<id>` (`table:…`, `field:…`, `view:…`, `record:…`,
`dashboard:…`). Reads give it; every command takes it in its own parameters (`id`, `ids`, `table`,
`before`), never a number, a title or `on`. A record is `{id, values}`, `values` keyed by field
id: read and written alike.

1. `table_create {"path"}` (its starter table `Table` may go: `table.delete`), or
   `table_inspect {"path"}` for an existing file: tables, fields, views, first records, ids.
2. `table_run {"path", "steps"}` with the last `revision` as `basis`. A step that makes something
   answers it with its `id` (records: `ids`); `"as": "t"` lets a later step write `"$t"` for it.
3. `table_check {"path"}`; look with `table_inspect {"path", "preview": true, "target":
   {"objectId": "view:…"}}`.

```json
table_create {"path": "Trip.ktable"}
table_run {"path": "Trip.ktable", "basis": "<revision>", "steps": [
  {"command": "table.delete", "params": {"id": "<Table>"}},
  {"command": "table.add", "params": {"title": "Tasks", "fields": [
    {"title": "Title", "name": "title"},
    {"title": "Status", "name": "status", "kind": "singleSelect",
     "options": {"choices": [{"name": "Open"}, {"name": "Done", "color": {"preset": "green"}}]}},
    {"title": "Due", "name": "due", "kind": "date"}]}}]}
table_run {"path": "Trip.ktable", "basis": "<revision>", "steps": [
  {"command": "record.add", "params": {"table": "<Tasks>", "records": [
    {"values": {"<title>": "Book the hotel", "<status>": "Open", "<due>": "2027-03-01"}},
    {"values": {"<title>": "Pack", "<status>": "Done"}}]}},
  {"command": "tableView.add", "params": {"table": "<Tasks>", "title": "Open",
    "filter": {"kind": "group", "conjunction": "and", "children": [
      {"kind": "condition", "field": "<status>", "operator": "is", "value": "Open"}]},
    "sorts": [{"field": "<due>", "direction": "ascending"}]}}]}
```

`<revision>` is the last `revision` an answer gave; `<Table>` the starter table's `id`;
`<Tasks>` the `id` table.add answered, `<title>`, `<status>`, `<due>` its fields' `id`s.

### When something is wrong

| You see | Do |
|---|---|
| `` is named by its id, `field:<id>` `` | copy the id from table_inspect or the answer; `"$t"` is a value, never a `values` key: key by the field's id in the next call |
| `is the editor's, not an agent's` | use the command or member it names |
| `` `target` … not taken``, `` `on` … not taken`` | name objects in the command's parameters |
| a value refused | write it as table_inspect reads it (a choice's name, `YYYY-MM-DD`, a link's `["record:…"]`) |
| a read value ends in `…` | it is cut: `file.read` gives it whole |
| `conflict` | read `others`, decide again, send with the new `revision` |
<!-- /agent-start -->

## Tools

| Tool | Does |
|---|---|
| `table_inspect` | The file: every table with its fields, views, record count and first 20 records, and the dashboards; `preview: true` draws it, `target: {"objectId"}` one object |
| `table_query` | The stored object model (`Table`, `Field`, `View`, `Record` …), by its own ids |
| `table_commands` | Finds commands by words (`record`, `field`, `view`, `dashboard`), each with its parameters |
| `table_run` | Runs 1 to 50 steps `{command, params, as?}` as one call; a failed step undoes the whole call |
| `table_check` | What is wrong with the file, as diagnostics |
| `table_create` | A new `.ktable` holding a starter table `Table`: `title` (text, primary), `status` (singleSelect: To do, In progress, Done), `notes` (longText); `table.delete {id}` removes it |
| `table_export` | Writes one table (the first, or the one `options` names) as a new CSV or Markdown file |
| `table_draft_ready`, `table_draft_reopen` | Asks the person to review your draft, or takes it back |

Every tool takes `path`. With `draft: true` your edits go to your draft; the person merges or
discards it.

## What you read is what you write

| Object | Read (table_inspect, answers) | Written by |
|---|---|---|
| Table | `{id, name, title, description?, primaryField?, fields, views}` | `table.add`, `table.set {id, title?, description?, primaryField?}` |
| Field | `{id, name, title, kind, required?, readonly?, options?, formula?}` | `field.add {table, …, before?}`, `field.set {id, …}` |
| View | `{id, title, kind, filter?, sorts?, groups?, rowHeight?, frozenColumnCount?, columns}` | `tableView.add {table, …}`, `tableView.set {id, …}` |
| Record | `{id, values}` | `record.add {table, records: [{values}], before?}`, `record.set {records: [{id, values}]}` |
| Dashboard | `{id, title, sourceTable?, layout, widgets}` | `dashboard.add {title, …}`, `dashboard.set {id, …}` |

A member left out of a read has no value; left out of a write, it stays as it is (a new object
takes the default). `name` (the key formulas use, `{name}`) is set when a table or field is made.

### Field kinds and values

| `kind` | A value | Options |
|---|---|---|
| `text`, `longText`, `url` | a text | `longText`: `showAs` (`text`, `markdown`) |
| `number` | a number | |
| `rating` | a whole number from 0 to `max` | `max` (1–10, default 5), `icon` (`star`, `heart`, `thumbs`) |
| `checkbox` | `true` or `false` | |
| `date`, `datetime` | `"2027-03-01"`, an ISO 8601 date and time | `dateFormat` (how the editor shows it) |
| `singleSelect`, `multiSelect` | a choice's `name`; a list of names | `choices: [{name, color?}]` |
| `linkToRecord` | the linked records' ids, `["record:…"]`; `[]` unlinks | `targetTable` (`table:…`), `allowMultiple`, `symmetricField` |
| `lookup`, `rollup` | read only | `linkField`, `targetField` (`field:…`); rollup `aggregation`: `count`, `sum`, `average`, `minimum`, `maximum`, `and`, `or`, `concatenate` |
| `formula` | read only | the field's `formula`: `{price} * {quantity}`, fields by `name` |
| `attachment` | a list of what `attachment.add` answered | |
| `user` | `{id, name}`, or a list of them | |
| `ai` | a text you write with `record.set` | `aiConfig` |

A colour is `{"preset": "<name>"}`, the name one of green, blue, yellow, red, purple, gray: a
choice's `color`, a column's `options.columnTone`, a widget's `config.color`.

`null` in `record.set` clears a value; a new record leaves the field out instead.

## Commands

Undo: `edit.undo {}`, `edit.redo {}` take back and put back your own steps.

| Thing | Commands |
|---|---|
| Tables | `table.add {title, name?, description?, fields?, views?}` (the first field names the records), `table.set {id, …}`, `table.delete {id}` |
| Fields | `field.add {table, title, name?, kind?, required?, readonly?, options?, formula?, before?}`, `field.set {id, …}`, `field.delete {id}`, `field.duplicate {id}`, `field.move {ids, before?}` |
| Views | `tableView.add {table, title, kind?, …settings}`, `tableView.set {id, …}`, `tableView.delete {id}` |
| Records | `record.add`, `record.set`, `record.delete {ids}`, `record.move {ids, before?}`, `record.duplicate {ids, before?}`, `record.history {id, limit?, cursor?}` |
| Reading | `file.read {table \| view, limit?, cursor?}`: records whole, a page at a time; `next` is the step for the rest |
| Files | `file.import {path, table?, writeMode?, sheet?}`, `attachment.add {table, name, mimeType, data}`, `attachment.get {hash}` |
| Dashboards | `dashboard.add {title, sourceTable?, widgets?, layout?}`, `dashboard.set {id, …}`, `dashboard.delete {id}` |
| Comments | `comment.list {resolved?}`, `comment.add {anchor, body}` → `{id}`, `comment.reply {id, body}`, `comment.edit {id, body}`, `comment.resolve {id, resolved?}`, `comment.move {id, anchor}`, `comment.delete {id}` (a comment, or a thread with all of its comments) |

`before` names the neighbour a new or moved object goes before; left out, the end. Several
records in one step are one undo step. The editor's other commands are refused with the one
above that does the same.

## Comments

A thread is on a place of one table, its `anchor`:

- a cell, or cells of one field: `{"ids": ["record:…"], "field": "field:…"}`;
- a range of cells: `{"ids": ["record:…", "field:…"]}`, the records first, then the fields;
- whole records or whole fields: `{"ids": ["record:…"]}`, `{"ids": ["field:…"]}`.

`comment.list` reads the anchor back with its table (`page`); a thread whose records or fields were
deleted stays, `orphaned: true`: `comment.move {id, anchor}` gives it a place again. `comment.edit`
changes your own comments only; answer another's with `comment.reply`.

## A view's settings

- `filter`: a group `{"kind": "group", "conjunction": "and" | "or", "children": […]}`; a child is
  a condition `{"kind": "condition", "field", "operator", "value"}` or a group. Operators: `is`,
  `isNot`, `isEmpty`, `isNotEmpty` (no `value`), `contains`, `doesNotContain`, `isGreater`,
  `isGreaterEqual`, `isLess`, `isLessEqual`, `isAnyOf`, `isNoneOf`, `hasAnyOf`, `hasAllOf`,
  `isExactly`, `isNotExactly`, `hasNoneOf`, `isWithIn`, `isBefore`, `isAfter`, `isOnOrBefore`,
  `isOnOrAfter`. An empty group shows every record. The operators of dates compare days
  (`"2026-06-13"`): for `file.read` and a picture a time's day is its day in UTC, and in the editor
  the day it shows in the person's time zone. A read answers a time as it is stored:
  `2026-06-14T02:30:00+08:00` is on `2026-06-13` in UTC.
  A field takes the operators of its kind; another is refused, and so is a blank value (`""`,
  `[]`). What a view holds already is taken back as it was read:
  - `text`, `longText`, `url`: `is`, `isNot`, `contains`, `doesNotContain`, `isEmpty`, `isNotEmpty`
  - `number`, `rating`, `autoNumber`: `is`, `isNot`, `isGreater`, `isGreaterEqual`, `isLess`,
    `isLessEqual`, `isEmpty`, `isNotEmpty`
  - `date`, `datetime`, `createdTime`, `lastModifiedTime`: `is`, `isNot`, `isWithIn`, `isBefore`,
    `isAfter`, `isOnOrBefore`, `isOnOrAfter`, `isEmpty`, `isNotEmpty`
  - `singleSelect`, `user`, `createdBy`, `lastModifiedBy`: `is`, `isNot`, `isAnyOf`, `isNoneOf`,
    `isEmpty`, `isNotEmpty`
  - `multiSelect`: `hasAnyOf`, `hasAllOf`, `isExactly`, `isNotExactly`, `hasNoneOf`, `isEmpty`,
    `isNotEmpty`
  - `checkbox`: `is`; `attachment`: `isEmpty`, `isNotEmpty`; any other kind: any operator
- `sorts`, `groups`: `[{"field", "direction": "ascending" | "descending"}]`, first to last; `[]`
  for none. Date fields sort chronologically. Unix milliseconds and times with an offset compare in
  UTC. A date or a time without an offset compares as written. A kanban view's columns are its first
  group's field.
- `rowHeight`: `short`, `medium`, `tall`, `extraTall`. `frozenColumnCount`: 0 or more.
- `columns`: `[{"field", "hidden"?, "width"?}]`. A listed column takes what its entry says
  (`hidden` left out: shown; `width` left out: 180); a column not listed keeps its settings. The
  columns' order is the fields' order (`field.move`).

## Links between tables

A `linkToRecord` field names its table in `options.targetTable`; its value is the linked records'
ids. Read the other table's records (`file.read {table}`) to find them, then write the list.

```json
table_run {"path": "Trip.ktable", "basis": "<revision>", "steps": [
  {"command": "table.add", "as": "people", "params": {"title": "People", "fields": [{"title": "Name", "name": "name"}]}},
  {"command": "field.add", "params": {"table": "<Tasks>", "title": "Owner", "name": "owner", "kind": "linkToRecord",
    "options": {"targetTable": "$people", "allowMultiple": false}}}]}
```

## What a call changed, and what others changed

Every answer has `revision`. Pass the last one as `basis`: the answer then lists `others`, what
others changed since, and a `conflict` (nothing ran) means they changed what your steps act on.
`changes` lists what your call changed, by the stored object model's ids (a record's id there is
the part after `record:`).

## Importing, exporting, previews

- `file.import {path}` brings a CSV, TSV or workbook in as a new table; with `table`, its rows go
  into that table: `writeMode: append` (left out) adds them after its records and changes none of
  its fields or records, `replace` deletes its records first. A new table's column of codes a
  number would change (`00123`, `+8613800138000`, a 19-digit card number) is text. Text you have
  goes into a file of the workspace first.
- `table_export {path, to}` writes the first table as CSV or Markdown; `options: {"tableId": "table:…"}`
  writes the table with that id. Without it, the answer's `note` for a file of several tables names
  the table written and those left out, with their ids.
- `table_inspect {preview: true, target: {objectId}}` draws a table, view, dashboard, or a field or
  record outlined; a diagnostic's `target` works as it is.

## Checks

`table_check` gives diagnostics: a `code`, `severity`, `message`, a `target` (`objectId`, and for a
record's value `path: "values.field:…"`) and, for some, a `fix` (a step as `table_run` takes it; run
it only when it is what the person asked for). It finds values that are not one of a select's
choices, empty required fields, duplicate primary values, values that do not fit their field,
broken links and lookups, formula errors, and dashboards on missing tables. The fix of a duplicate
primary value puts a number after it (`Rent 2`). A `fix` runs as it is and never drops a value: `"3"`
in a number field becomes 3, `"three"` has no `fix`. That number, a formula and a required value are
yours to write, and the `message` names the command that takes them.

## Examples

Change a record and move it first, hide a column and freeze one:

```json
table_run {"path": "Trip.ktable", "basis": "<revision>", "steps": [
  {"command": "record.set", "params": {"records": [{"id": "<Pack>", "values": {"<status>": "Open", "<due>": "2027-02-20"}}]}},
  {"command": "record.move", "params": {"ids": ["<Pack>"], "before": "<Book the hotel>"}},
  {"command": "tableView.set", "params": {"id": "<Open>", "frozenColumnCount": 1,
    "columns": [{"field": "<due>", "width": 120}, {"field": "<status>", "hidden": true}]}}]}
```

A dashboard counting tasks by status:

```json
table_run {"path": "Trip.ktable", "basis": "<revision>", "steps": [
  {"command": "dashboard.add", "params": {"title": "Overview", "sourceTable": "<Tasks>",
    "widgets": [{"id": "widget:by-status", "title": "By status", "kind": "bar",
      "query": {"aggregation": "count", "groupByField": "<status>"}}],
    "layout": [{"widgetId": "widget:by-status", "x": 0, "y": 0, "width": 6, "height": 4}]}}]}
```

In these, `<Pack>` and `<Book the hotel>` are the ids of the records of those titles, `<Open>` the
view's id.
