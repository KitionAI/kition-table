# The table file format

What a Kition Table file holds. The sections outside the generated part are written by hand; see
kition-base's `docs/platform/kit-format-page.md` for what each holds, and
`docs/platform/data-architecture.md` for the layers they build on.

## The file and its entries

Kition Table edits one kind of file, **`.ktable`**, Kition's own table file, media type
`application/vnd.kition.table+zip`. It is the Kition document file of `KitModel` M25 to M27, read
and written by kition-base's `kition-container` (`crates/engine/file/src/container.rs` holds this
format's parameters). A ZIP whose entries are, in this order:

| Entry | Compression | Content |
| --- | --- | --- |
| `mimetype` | stored, first, no extra field | `application/vnd.kition.table+zip` |
| `meta.json` | DEFLATE | `format` (`kition.table`), `formatVersion` (1), `kit` (`kit.table`), `kdm` (1), `schemaVersion` (the document's minimum schema version), `docId` |
| `content.json` | DEFLATE, level 6 | the document's content in the KDM content encoding: the objects below, their state and nothing else |
| `assets/<sha256>` | DEFLATE | in a package only: the bytes of an attachment the content names, under the SHA-256 of the bytes in lower-case hexadecimal |

Every entry carries the ZIP's fixed date, so the same content is the same bytes. The file holds no
history: no change log, no record history, no deleted object, no view of the table (the selected
cell, the scroll position, the search). It holds no database either: the engine works out its
index of the open document from `content.json` when the file opens.

An attachment is an asset reference (`{"asset": "kition-asset:<sha256>", "mime": …}`, `KitModel`
M30) in its record's cell. Usually the host keeps the bytes, and the file holds only the
reference. When the bytes were added where no host keeps assets (a headless run, a sample, a
conformance fixture), the engine saves the document as a **package**: the same file with the bytes
beside the content under `assets/<sha256>`. The reference is the same either way: whether the
engine holds an asset's bytes is the state of its session, not of the file, and a session opened
from a package holds those bytes. Any other entry with a safe name is kept byte for byte and
written back after these.

A reader refuses a file, opening nothing, with one of three codes: `not-a-table` (no stored
`mimetype` first entry naming the table's media type, or a `meta.json` that names another format),
`too-new` (a newer `formatVersion`) and `damaged` (a missing entry, an unsafe or repeated entry
name, encryption, ZIP64, a size or count over the limits, a `meta.json` that names another kit or
no document, a `content.json` that is no content: one with a `version` is a host's snapshot, which a
file never holds).

A new table file is a `.ktable` (`kit.json` `creates`) holding one starter table. CSV, TSV and
workbook (XLSX, XLSM, XLS, ODS) files are imported into a new table (`file.import`); CSV and Markdown are exports
(`file.export`).

## The kit's own value types

The values that are not shared types, with an example of each. Every member is lower camel case and
every word value lower camel case (`KitModel` M28); a member that is not set is left out, and no
value is `null`. The commands, the API and the editor use the same words (`longText`,
`symmetricField`, `rowHeight`).

A document is one `Base` object, the root, with an ordered list of `Table`s and of `Dashboard`s. A
table has ordered lists of `Field`s, `View`s and `Record`s; a field has its select options as
`Choice` objects, and a view its filters, sorts and groups as `Filter`, `Sort` and `Group` objects.
Every reference between objects is an object id, never a number: the numeric ids the commands
take (`tableId: 1`) are the engine's, given when the file opens.

A **field's kind** (`Field.kind`) is one of 24 words: `text`, `longText`, `number`, `date`,
`datetime`, `singleSelect`, `multiSelect`, `checkbox`, `url`, `attachment`, `documentLink`,
`formula`, `ai`, `rating`, `user`, `linkToRecord`, `lookup`, `rollup`, `button`, `createdTime`,
`lastModifiedTime`, `createdBy`, `lastModifiedBy`, `autoNumber`. Its **options** hold what the
type reads, tables and fields by object id:

```json
{ "targetTable": "<table id>", "allowMultiple": false }
{ "linkField": "<field id>", "targetField": "<field id>", "multiValueMode": "concatenate" }
{ "max": 5, "icon": "heart" }
{ "dateFormat": "yearMonthDayDash" }
{ "label": "Open", "action": { "kind": "openUrl", "url": "https://kition.ai" } }
{ "aiConfig": { "kind": "summarize", "sourceField": "<field id>", "maxWords": 40 } }
```

A **value** (`Record.values`, by the field's object id) holds the value itself for most fields, as it
was written: a text, a number, `true`, a date as `2026-12-06` or `2026-12-06T10:00:00Z`, a list.
Three kinds of field keep their content in objects, so that two people editing at once both keep
their edit: a `singleSelect` cell holds the id of one of the field's `Choice`s (a `multiSelect`
cell a list of them), so renaming an option renames it in every cell; a `longText` cell holds the
id of a `CellText` object whose `text` merges character by character; a link between records is a
`Link` object (`from`, `field`, `to`), not a cell. An attachment cell holds a list of asset
references, and a document link cell a `kdm.Link`:

```json
[{ "asset": "kition-asset:<sha256>", "mime": "image/png", "name": "plan.png", "size": 48213 }]
{ "kind": "link", "target": { "path": "notes/Plan.md" } }
```

Computed fields (`formula`, `lookup`, `rollup`, `autoNumber`, the created and modified times and
people) store no values: the engine works their values out when the document opens. A record's
`createdAt` and the `createdAt` and `updatedAt` of every object are ISO 8601 UTC times with
milliseconds (`2026-12-06T10:00:00.000Z`); `createdBy` names who added the record: the
person (`person:…`), or the agent acting for them (`agent:…`); empty for a write of the kit itself.

A **view's settings** are its `config` (`{ "rowHeight": "tall", "frozenColumnCount": 1 }`) and four
containers, so that two people changing them at once both keep their change: its `Filter`s (groups
and conditions, each naming its group by `parent`), its `Sort`s and `Group`s (`{ "field": "<field
id>", "direction": "descending" }`), and the maps `hiddenFields`, `layout` and `widths`, one entry per
column, keyed by the field's object id (`"widths": { "<field id>": 120 }`). A condition's
`operator` is one of the editor's operators (`is`, `isNot`, `contains`, `isAnyOf`, `isGreater`,
`isBefore`, `isEmpty`, …) and its `value` what it compares with.

A **dashboard** keeps its place among the dashboards and the table it reads in `config`, and its
widgets as `Widget` objects, each with its id as `key`, its `title`, `kind` (`metric`, `bar`,
`line`, `pie`, `table`), `query`, the rest of what was written as `settings`, and its place on the
dashboard's grid as `layout`:

```json
{ "$type": "Widget", "key": "w1", "title": "Done", "kind": "metric",
  "query": { "aggregation": "countTrue", "field": "<field id>" },
  "settings": { "id": "w1", "valueLabel": "Done" },
  "layout": { "x": 0, "y": 0, "width": 4, "height": 2 } }
```

The `meta` of a base, a table and a field belongs to the host that wrote it: the kit stores it as
it was given and reads nothing in it.

## Units

A table has few measured values; it keeps its domain's units (`KitModel` M29):

| Value | Unit |
| --- | --- |
| `createdAt`, `updatedAt` | an ISO 8601 UTC time with milliseconds |
| a `date` or `datetime` cell | the text as written; the editor writes `2026-12-06` and `2026-12-06T10:00:00Z`, and an import writes a date it recognises (`2026/12/6 10:00`) as `2026-12-06T10:00:00`, with an offset only when the file has one |
| `View.widths` | pixels of the editor's grid at 100% zoom, 40 to 1200 |
| a widget's `layout` | `gridColumn` and `gridRow`, below: a dashboard's grid is 12 columns across, its rows 80 pixels high |
| `rating` options' `max`, a cell of a `rating` field | a count of symbols |

## Kept members

The kit reads no interchange format into the document, so it keeps nothing for one. It does keep
what editors and hosts write that it does not read: a member of a field's options, an AI config, a
view's config, a dashboard's config or a widget the kit does not know is stored as it was written
(lower camel case when its name is one of the kit's words) and read back the same; a `meta` is the
host's. The container keeps entries it does not know (above).

## What can be linked to

A link's `view` (`KitLinks` LR-S2) names a place in a table file as the editor opens it (`document.view`,
`document/reveal`): `{ "path": "tables/<id>" }` (a table, with its first view),
`{ "path": "tables/<id>/views/<id>" }` (a view), `{ "path": "tables/<id>/records/<id>" }`,
`{ "path": "tables/<id>/fields/<id>" }`, `{ "path": "tables/<id>/records/<id>/fields/<id>" }` (one
cell), or `{ "path": "dashboards/<id>" }`. A table, view, field or record is named by the number the
engine gives it when the file opens: objects are numbered kind by kind in the order they were made,
so the same file opens with the same numbers. While the file is open a number stays its object's;
once an object is deleted and the file saved, the objects made after it move up. A dashboard is
named by its id.

## Round trip

`.ktable` is the kit's only file and keeps everything the schema describes. CSV, TSV and workbook files
(XLSX, XLSM, XLS, ODS) are read once into a table, a new one or an existing one (appended to, replaced, or updated by a
key): each column becomes a field whose type is read from its values, each row a record. Of a workbook
one sheet's cell values are read (the sheet chosen, or the first visible one), not its
formatting or macros. Nothing links the table to the file afterwards. CSV and Markdown exports write a
table's records as text; they are not read back as the same table.

<!-- kition-format:begin (generated by kition-base tools/format-page.mjs from the schema; edit the schema, not this text) -->

## Object types

Generated from the kit's `model/schema.json` (`kit.table`, schema version 1). The root type is `Base`. A field left out of an object is empty (KitModel M5); a value's kinds are KitModel's field kinds, and a described value has the shape given here (KitModel M31).

### `Base`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `color` | json | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) | optional, The base's colour, one of the editor's named tones: { "preset": "<tone>" }; left out, none. |
| `createdAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `dashboards` | list | `Dashboard` |  |
| `description` | string |  |  |
| `icon` | string |  |  |
| `meta` | json | any | optional, The host's own data about the document, stored as it was given: the kit reads nothing in it, and its member names are the host's. |
| `tables` | list | `Table` |  |
| `title` | string |  |  |
| `updatedAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |

### `CellText`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `field` | string |  |  |
| `record` | string |  |  |
| `text` | text | plain text |  |

### `Choice`

tool id `choice:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `color` | json | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) | optional, The option's colour, one of the editor's named tones: { "preset": "green" \| "blue" \| "yellow" \| "red" \| "purple" \| "gray" }; left out, the editor picks one from the name. |
| `name` | string |  |  |

### `Comment`

tool id `comment:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `author` | string |  |  |
| `body` | text | plain text |  |
| `created` | string |  | optional |
| `mentions` | json | [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions) | optional |
| `name` | string |  | optional |

### `CommentThread`

tool id `thread:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `anchor` | json | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor) |  |
| `comments` | list | `Comment` |  |
| `resolved` | boolean |  | optional |

### `Dashboard`

tool id `dashboard:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `config` | json | [`DashboardConfig`](#dashboardconfig) | optional |
| `title` | string |  |  |
| `widgets` | list | `Widget` |  |

### `Field`

tool id `field:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `aiPrompt` | text | plain text |  |
| `choices` | list | `Choice` |  |
| `createdAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `formula` | string |  | optional |
| `kind` | enum | one of `text`, `longText`, `number`, `date`, `datetime`, `singleSelect`, `multiSelect`, `checkbox`, `url`, `attachment`, `documentLink`, `formula` and 12 more |  |
| `meta` | json | any | optional, The host's own data about the field, stored as it was given: the kit reads nothing in it, and its member names are the host's. |
| `name` | string |  |  |
| `options` | json | [`FieldOptions`](#fieldoptions) | optional, The settings the field's kind reads. A select's choices are not here: they are the field's `choices`. |
| `otherChoices` | list | `Choice` |  |
| `readonly` | boolean |  | "read only" |
| `required` | boolean |  | "required" |
| `title` | string |  |  |
| `updatedAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |

### `Filter`

tool id `filter:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `conjunction` | string |  | optional |
| `field` | ref | `Field` | optional |
| `key` | string |  | optional |
| `kind` | enum | one of `group`, `condition` |  |
| `operator` | enum | one of `is`, `isNot`, `isEmpty`, `isNotEmpty`, `contains`, `doesNotContain`, `isGreater`, `isGreaterEqual`, `isLess`, `isLessEqual`, `isAnyOf`, `isNoneOf` and 10 more | optional, A condition's comparison; the editor offers the ones that suit the field's kind. |
| `parent` | ref | `Filter` | optional |
| `value` | json | string, or number, or boolean, or array of string, or number, or boolean | optional, A condition's value to compare the field's value with: a text, a number, true or false, or a list of them (`isAnyOf`); left out by `isEmpty` and `isNotEmpty`. |

### `Group`

tool id `group:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `direction` | enum | one of `ascending`, `descending` |  |
| `field` | ref | `Field` | optional |
| `key` | string |  | optional |

### `Link`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `field` | ref | `Field` |  |
| `from` | ref | `Record` |  |
| `to` | ref | `Record` |  |

### `Record`

tool id `record:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `createdAt` | string |  | optional, read-only |
| `createdBy` | string |  | optional, read-only |
| `updatedAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `values` | map | entries `*` | The record's values: a field's object id to the record's value in that field. |

`Record.values` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`Cell`](#cell) |  |  |  |

### `Sort`

tool id `sort:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `direction` | enum | one of `ascending`, `descending` |  |
| `field` | ref | `Field` | optional |
| `key` | string |  | optional |

### `Table`

tool id `table:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `createdAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `description` | string |  | optional |
| `fields` | list | `Field` |  |
| `meta` | json | any | optional, The host's own data about the table, stored as it was given: the kit reads nothing in it, and its member names are the host's. |
| `name` | string |  |  |
| `primaryField` | ref | `Field` | optional |
| `records` | list | `Record` |  |
| `title` | string |  |  |
| `updatedAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `views` | list | `View` |  |

### `View`

tool id `view:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `config` | json | members `frozenColumnCount`, `rowHeight`, `coverField`, `*` | optional, The view's settings that change as a unit. Its filters, sorts, groups and columns are its own objects and maps. |
| `createdAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `filters` | list | `Filter` |  |
| `groups` | list | `Group` |  |
| `hiddenFields` | map | entries `*` | The hidden columns: a field's object id to its place among them, from 0. |
| `kind` | enum | one of `grid`, `kanban`, `calendar`, `gallery` |  |
| `layout` | map | entries `*` | The columns' order and freezing in the view: a field's object id to its place. |
| `locked` | boolean |  | "locked" |
| `sorts` | list | `Sort` |  |
| `title` | string |  |  |
| `updatedAt` | string |  | optional, read-only, bookkeeping (left out of change sets) |
| `widths` | map | entries `*` | The columns' widths: a field's object id to its width, 40 to 1200 pixels. A column without an entry has the grid's default width. |

`View.config` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `frozenColumnCount` | number (≥ 0, ≤ 9223372036854776000, multiple of 1) |  |  | How many columns from the left stay in place when the grid scrolls. |
| `rowHeight` | one of `short`, `medium`, `tall`, `extraTall` |  |  | The height of the grid's rows; left out, `short`. |
| `coverField` | string |  |  | The object id of the attachment field whose first picture a gallery or board card shows. |
| `*` | any |  |  | A setting the kit does not read, stored as it was written. |

`View.hiddenFields` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | integer |  |  | The column's place among the hidden columns. |

`View.layout` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | object: `position`, `frozen` |  |  |  |

`View.layout.*` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | integer |  |  | The column's place, from 0. |
| `frozen` | boolean |  |  | Whether the column stays in place when the grid scrolls. |

`View.widths` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | integer | pixels |  |  |

### `Widget`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `key` | string |  |  |
| `kind` | string |  | optional |
| `layout` | json | [`WidgetPlace`](#widgetplace) | optional |
| `query` | json | [`WidgetQuery`](#widgetquery) | optional |
| `settings` | json | [`WidgetSettings`](#widgetsettings) | optional |
| `title` | string |  | optional |

## Definitions

The value shapes the schema defines once and names by `type` (KitModel M31):

### `AiConfig`

What the host's model does for an AI field. The instruction of the action is the field's `aiPrompt` text, not a member here. A member the kit does not read is stored as it was written.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `summarize`, `translate`, `extract`, `improve`, `customize`, `classify`, `textGeneration`, `imageGeneration`, `imageCustomization` |  |  | The action. |
| `sourceField` | string |  |  | The object id of the field it reads; `customize`, `textGeneration` and `imageCustomization` need none. |
| `sourceFieldName` | string |  |  | The name of the field it reads, when it names it by name. |
| `targetLanguage` | string |  |  | translate: the language to write. |
| `categories` | array of string |  |  | classify: the categories, two or more. |
| `maxWords` | integer |  |  | The most words of an answer. |
| `enabled` | boolean |  |  | `false` turns the action off; left out, it is on. |
| `autoUpdate` | boolean |  |  | Whether the field runs again when its source changes. |
| `runtimeModel` | string |  |  | The model the field asks the host for. |
| `aspectRatio` | string |  |  | imageGeneration, imageCustomization: the picture's shape, such as `16:9`. |
| `imageUseCase` | one of `coverIllustration`, `inlineIllustration`, `infographicDiagram`, `productShowcase`, `iconBrand`, `other` |  |  | imageGeneration, imageCustomization: what the picture is for; left out, `inlineIllustration`. |
| `imageSize` | one of `1024x1024`, `1024x1536`, `1536x1024` |  |  | imageGeneration, imageCustomization: width by height in pixels. |
| `imageCount` | integer |  |  | imageGeneration, imageCustomization: how many pictures to make. |
| `imageQuality` | one of `low`, `medium`, `high` |  |  | imageGeneration, imageCustomization: the quality asked for; left out, `low`. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

### `ButtonAction`

What a button does, told apart by `kind`.

Value: object tagged by `kind`: `openUrl`, `runWorkflow`.

Told apart by `kind`:

- `openUrl`: `url`: string
- `runWorkflow`: `workflowId`: string, or number

### `Cell`

A record's value in one field. Most fields store the value itself, which the kit does not check against the field's type: a text, a number, `true` or `false`, a date as written, a list. A singleSelect stores the object id of one of the field's `Choice`s, a multiSelect a list of them, a longText the object id of the `CellText` holding its text, an attachment field a list of attachments, a documentLink a `kdm.Link`. The kit writes no cell for a computed field (formula, lookup, rollup, autoNumber, the created and modified times and people) and none for a linkToRecord field, whose links are `Link` objects.

Value: string, or number, or boolean, or array of [`Cell`](#cell), or [`CellObject`](#cellobject).

### `CellObject`

An object in a cell: an attachment, the shared asset reference (it holds `asset`; whether a session holds its bytes is the session's, never the file's), a document link (it holds `target`), or another object stored as it was written, such as an attachment named by a web address (`{"url", "name", "mimeType"}`).

Value: object that is one of `asset`, `target`.

Told apart by the one member it holds:

- `asset`: [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- `target`: [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)
- none of them: object

### `DashboardConfig`

What a dashboard keeps as a unit. Its widgets' places are each widget's `layout`. A member the kit does not read is stored as it was written.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `order` | number |  |  | Its place among the dashboards, smallest first. |
| `sourceTable` | string |  |  | The object id of the table its widgets read. |
| `layout` | `[]` |  |  | Present, and always empty, when the dashboard has a layout: the places are in its widgets. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

### `FieldOptions`

A field's settings, each read by the field types named in its description. A member the kit does not read (an editor's own) is stored as it was written.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `targetTable` | string |  |  | linkToRecord: the object id of the table whose records the field links to. |
| `allowMultiple` | boolean |  |  | linkToRecord, user: `false` allows one linked record or person per cell; left out, many. |
| `symmetricField` | string |  |  | linkToRecord: the object id of the target table's link field that links back. |
| `linkField` | string |  |  | lookup, rollup: the object id of this table's linkToRecord field to follow. |
| `targetField` | string |  |  | lookup, rollup: the object id of the linked records' field to read; a rollup without it counts the linked records. |
| `multiValueMode` | one of `list`, `concatenate` |  |  | lookup: the values as a list (left out: `list`) or joined into one text. |
| `aggregation` | one of `count`, `sum`, `average`, `maximum`, `minimum`, `and`, `or`, `concatenate` |  |  | rollup: how the linked values combine. |
| `max` | integer |  |  | rating: the highest rating, 1 to 10; left out, 5. |
| `icon` | one of `star`, `heart`, `thumbs` |  |  | rating: the symbol shown; left out, `star`. |
| `dateFormat` | one of `yearMonthDaySlash`, `yearMonthDayTimeSlash`, `yearMonthDayTimeZoneSlash`, `yearMonthDayDash`, `yearMonthDayTimeDash`, `yearMonthDayTimeZoneDash`, `monthDayDash`, `monthDayYearSlash`, `dayMonthYearSlash` |  |  | date, datetime: how the value is shown; the stored value does not change. |
| `showAs` | one of `text`, `markdown` |  |  | longText: the text shown as written or as rendered Markdown. |
| `label` | string |  |  | button: the button's text; left out, the field's title. |
| `action` | [`ButtonAction`](#buttonaction) |  |  | button: what a press does. |
| `aiConfig` | [`AiConfig`](#aiconfig) |  |  | ai, and a text, longText or attachment field the host's model fills: what the model does. |
| `startAt` | integer |  |  | autoNumber: the first number. |
| `columnTone` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | The colour the editor gives the column, one of its named tones: { "preset": "slate" \| "amber" \| "sky" \| "violet" \| "emerald" \| "cyan" \| "blue" \| "rose" }; left out, a tone by the field's kind. |
| `description` | string |  |  | What the field is for, as the editor shows it. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

### `WidgetPlace`

A widget's place on its dashboard's grid.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | [`gridColumn`](#domain-units) | required | Its left edge. |
| `y` | number | [`gridRow`](#domain-units) | required | Its top edge. |
| `width` | number | [`gridColumn`](#domain-units) | required | Its width. |
| `height` | number | [`gridRow`](#domain-units) | required | Its height. |
| `minWidth` | number | [`gridColumn`](#domain-units) |  | The narrowest it may be made. |
| `minHeight` | number | [`gridRow`](#domain-units) |  | The lowest it may be made. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

### `WidgetQuery`

What a widget shows of its dashboard's table, with fields by object id. A member the kit does not read is stored as it was written.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `aggregation` | one of `count`, `countTrue` |  |  | `count` counts the records; `countTrue` the records whose `field` holds a true value. Left out, `count`. |
| `field` | string |  |  | The object id of the field `countTrue` reads. |
| `groupByField` | string |  |  | The object id of the field whose values are the chart's categories. |
| `filters` | array of object: `field`, `operator`, `value`, `*` |  |  | The records it counts: those every filter keeps. |
| `columns` | array of string |  |  | A `table` widget's columns: field object ids, in order. |
| `limit` | integer |  |  | A `table` widget's most rows; left out, 10. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

`WidgetQuery.filters[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `field` | string |  |  | The object id of the field it reads. |
| `operator` | one of `is`, `isNot`, `isEmpty`, `isNotEmpty` |  |  | The comparison: `is` and `isNot` compare the value as it is stored, `isEmpty` and `isNotEmpty` test for a value (a checkbox's `false` is empty). |
| `value` | any |  |  | The value `is` and `isNot` compare with. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

### `WidgetSettings`

The rest of a widget as it was written, beside its `title`, `kind` and `query`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  |  | The widget's id as it was written (its `key`). |
| `description` | string |  |  | What the widget shows, in words. |
| `config` | object: `valueLabel`, `color`, `categoryOrder`, `*` |  |  | How the widget shows its answer. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

`WidgetSettings.config` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `valueLabel` | string |  |  | A `metric` widget's label. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | The colour of its marks, one of the kit's named tones: { "preset": "green" \| "blue" \| "yellow" \| "red" \| "purple" \| "gray" }; left out, the theme's. |
| `categoryOrder` | array of string |  |  | A chart's categories in the order shown. |
| `*` | any |  |  | A member the kit does not read, stored as it was written. |

## Domain units

The units of the kit's domain the schema declares (`units`), beside KitModel M29's; a `unit` names one of them:

| Unit | What it is |
| --- | --- |
| `gridColumn` | one column of a dashboard's grid, which is 12 columns across, the first column 0 |
| `gridRow` | one row of a dashboard's grid, 80 pixels high, the first row 0 |

## Shared types

The shared types this format stores, defined in kition-base:

- [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor)
- [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions)
- [`kdm.Link`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmlink)

## Not yet described

The schema describes every value.

<!-- kition-format:end -->

## A minimal file

The `content.json` of a new table file (`Plan.ktable`, which holds the starter table) after one
record was added, with short ids for reading (a real file's ids are UUIDs, its document id too).
A test checks that it is what the kit stores, but for the ids and times it makes:

```json
{
  "kdm": 1,
  "kit": "kit.table",
  "docId": "doc",
  "schemaVersion": 1,
  "objects": {
    "base": {
      "$type": "Base", "title": "Plan", "description": "", "icon": "", "tables": ["t1"],
      "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "t1": {
      "$type": "Table", "name": "table", "title": "Table", "description": "", "primaryField": "f1",
      "fields": ["f1", "f2", "f3"], "views": ["v1"], "records": ["r1"],
      "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "f1": {
      "$type": "Field", "name": "title", "title": "Title", "kind": "text", "required": true, "readonly": false, "formula": "",
      "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "f2": {
      "$type": "Field", "name": "status", "title": "Status", "kind": "singleSelect", "required": false, "readonly": false, "formula": "",
      "choices": ["c1", "c2", "c3"], "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "c1": { "$type": "Choice", "name": "To do" },
    "c2": { "$type": "Choice", "name": "In progress" },
    "c3": { "$type": "Choice", "name": "Done" },
    "f3": {
      "$type": "Field", "name": "notes", "title": "Notes", "kind": "longText", "required": false, "readonly": false, "formula": "",
      "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "v1": {
      "$type": "View", "title": "All", "kind": "grid", "locked": false,
      "createdAt": "2026-12-06T10:00:00.000Z", "updatedAt": "2026-12-06T10:00:00.000Z"
    },
    "r1": {
      "$type": "Record", "values": { "f1": "Write the plan", "f2": "c1" }, "createdBy": "person:local",
      "createdAt": "2026-12-06T10:05:00.000Z", "updatedAt": "2026-12-06T10:05:00.000Z"
    }
  }
}
```

- `kdm`, `kit`, `docId`, `schemaVersion`: the KDM version, the kit, the document's id (the one
  `meta.json` names) and its minimum schema version.
- `objects`: every object by its id; the `Base` is the root.
- `base`: the document's title (the file's name without `.ktable`), its description and icon
  (empty; it has no colour, so `color` is left out), its one table, and the times it was made and
  last changed.
- `t1`: the starter table: its name (the key commands and formulas use), its title, its primary
  field, its fields, views and records in order.
- `f1`, `f2`, `f3`: the fields `title` (text, required, the primary field), `status` (a single
  select) and `notes` (a long text); no field has options, so none stores `options`.
- `c1` to `c3`: the status field's options, in order, without colours.
- `v1`: the table's one view, a grid named `All`, with no settings.
- `r1`: the record: its title as text, and its status as the id of the option `To do`. Its notes
  are empty, so it has no cell for them and no `CellText`. `createdBy` names who added it:
  `person:local`, the person of a session that names none.
