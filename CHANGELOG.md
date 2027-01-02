# Changelog

Changes to Kition Table, newest first. A version is the `version` in `kit.json`.

## Unreleased

- The name of an option can be typed without a stop in a field's settings. The box lost the focus after each letter.

## 0.2.2027010117

- When an import updates records by key, a second row for a key first seen in the file updates
  the record the first row created. It used to create a duplicate. A key also keeps its fields and
  choices distinct, so a choice named `Dark Blue` no longer matches the two choices `Dark` and `Blue`.
  An import skips a row with no choices in a multi-select key, even if the cell contains commas.

- Date and time fields sort and group chronologically. A time written with an offset could come
  after a later time, and dates held as Unix milliseconds sorted apart from dates held as text.
- `table_create` takes no `size`, and refuses one: a table document has no size of its own. It took a size and made the same file without it.

## 0.2.2026123007

- In a shared table, undoing the deletion of a record leaves the modified time of the records that link to it.
- A record that a command adds where nobody is named has `person:local` as its `createdBy`, as a comment has.

## 0.2.2026122913

- Changes since 0.2.2026122801.

## 0.2.2026122821

- A filter whose list holds numbers (`isAnyOf [1]`) stays in the filter menu. The menu showed none, and adding
  a condition there replaced it.
- The picture of a grouped view has the editor's groups, one for each value. Two values that show the same text
  were one group there, and the groups inside it came twice.

## 0.2.2026122801

- What the grid copied pastes back cell for cell: a comma, a quote, a line break or an empty cell
  stays in its cell. A cell reading `Doe, Jane` was pasted into two and overwrote the one beside it,
  an unchecked checkbox came back checked and a rating as text. Line breaks alone paste nothing.
- Appending rows to a table whose fields still have the names of a new table keeps its records. The
  editor deleted every one of them.
- An append that leaves the choice of fields to the engine (`file.runImport`, `schemaMode: auto`) looks
  for records as it writes, and keeps the table when it holds any. It looked only at the names of the
  fields, so a record typed while the import was prepared was deleted.
- The import dialog marks a sheet too large to read in the list of sheets and says why, whichever sheet
  it shows. Only choosing it said so.
- The import takes the sheet its preview showed, not the first one. A sheet with a cell far away
  from its data is refused with its name and size, and another sheet of the workbook can be chosen;
  it could use up the editor's memory. So could a CSV file with one row that reaches far.
- A CSV file in GB18030, Windows-1252 or UTF-16 is read, and the import says which encoding it
  found. An exported CSV starts with the UTF-8 mark, so Excel on Windows reads its text.
- After an import, or a step of an agent, that failed, Undo still reaches the edits made before it.
- A button opens only a web or mail address. The address comes with the file, and any script, file
  or other program's address was opened on a click.
- A file that cannot be imported is refused with all six formats that can be: CSV, TSV, XLSX, XLSM, XLS and ODS. Three were left out.
- A filter by day finds a time on the day the grid shows it. In China a time between midnight and 8 in
  the morning was found only on the day before. The agent's guide says which day a filter reads for
  `file.read` (UTC's), and that a time is answered as it is stored.
- An import can be undone. One Undo takes it back whole, with the records Replace current table deleted
  and the fields it changed; an agent's `edit.undo` takes back its own. Undo passed over it, and the
  replaced records came back only from the version history.
- An import into the table on screen shows whole. Of more than 500 new rows only the last ones showed,
  and the records Replace current table deleted stayed, until the table was opened again.
- A CSV or TSV file of one column, a list of e-mail addresses for one, imports as a table of one column.
  It was refused as an invalid file.
- `table_check` gives a `fix` only where it runs as it is. An empty required field and a formula that
  fails or names an unknown field have none any more: their commands lacked the value only the author
  can give, and were refused. The message names the command that takes it. A fix the record's required
  fields would refuse is not given either.
- `table_check` takes for a date what the grid shows and a filter finds as one: a time stored as a
  number was an error, and its fix cleared it. No fix clears a value any more: `three` in a number field
  is reported without one. The grid and a filter read a time written without seconds
  (`2026-06-13T18:30Z`), and the record's panel shows a time stored as a number.
- A date column written as `2024/1/3` imports as dates, with a time too: it was a date field whose cells
  held text, which no filter by day found and the check reported row by row. `3/4/2024`, whose day and
  month cannot be told apart, stays text.
- Leaving a field of the record's panel that nobody changed writes nothing. It cleared a value the field
  cannot show (`2024/1/3`, `three` in a number field) and cut the milliseconds of a time.
- The record's panel and the date picker read a date as the grid does: `0099-01-02` was the year 1999, a
  time without an offset moved an hour where the clocks had just changed, and an offset no clock has
  (`+25:99`) was calculated with.
- The search finds a date as its cell shows it, in the field's format and the time zone of the page. In
  China a time shown as `2026-12-26 07:00` was found by `2026-12-25`, the text in the file, and a column
  written `26/12/2026` not at all. A dashboard's filter by day counts the times of the day the grid
  shows, and its table widget writes a date as the grid does. All of them, the record's panel and
  `table_check` take a time with its letters in lower case (`2026-12-25t23:00:00z`) for a time.
- The import tells two sheets apart whose names differ by a space at the end alone. It read the first
  of them for both, and Replace current table took its rows.
- A workbook whose first sheet is empty can be imported: the import says that the sheet is empty and
  lets another be chosen. It was refused for having no header row.
- A click on the grid is not lost while another person or an agent edits the table. Until the grid had
  been drawn again, a click on a column's arrow or on a checkbox did not open the menu or tick the box,
  and the grid went blank for a moment.
- A click or a drag on the grid never changes a cell, a row or a column other than the one it was on,
  when somebody else's change puts another there before the button is released. Regenerate wrote over the
  text of the record that had come under the pointer. Nor does a click take back a tick or a rating
  another person gave a moment before.
- A view sorted or grouped by a number field orders numbers by their value. Decimals and negative
  numbers came in the order of their digits: 1.3, 1.5, 1.25 and -1, -5, -10. Grouped records of one
  value stay together: values that sort alike (`Apple` and `apple`) could split a group in two, and
  collapsing one of the two collapsed both.
- Importing into a checkbox field reads the words files write it with: `1`, `y`, `x`, `on`, a check mark
  or a ticked box, and `0`, `n`, `off`, a cross mark or an empty box, besides `true` and `yes`, which
  were the only ones that checked it. Pasting into the grid unchecks a box for the same ones. A cell that
  says neither yes nor no is left out and counted in the import's `warnings`, which the editor shows, so
  an update keeps the record's box.
- An import that updates records writes the cells a row has and no others. Of two rows for one record the
  second put back what the first had changed.
- `tableView.add` and `tableView.set` from the agent tools refuse a filter operator the field's kind
  does not take, naming the ones it does, and a blank value. The call answered OK and the view left
  the condition out, so it showed every record: `contains` on a multiSelect field, `isGreater` on a
  date. A filter a view holds is still written back as it was read. When somebody else changed the
  field to a kind that compares otherwise since the agent read it, the call is a conflict.
- An export that names no table, of a file with several, says which table it holds and which it
  leaves out, with their ids and records. `table_export` of a new file with a filled second table
  wrote the empty starter table's header and said nothing about the other.
- Agents work with comments: they list, start, answer, resolve, move and delete threads on cells,
  records and fields, and change the words of their own. A comment is written as its caller: an agent
  gives no `author`, `name` or `created`.
- An undo back to what the file holds leaves nothing unsaved, an agent's and another person's too. A failed agent call
  that was taken back left the table unsaved, and the agent's earlier steps could not be undone. The same
  holds after a save that failed, for comments the host kept beside the file, and in a shared table
  when the room's answer comes after the undo.
- A table file another program wrote keeps what that program put into it beside the table when it is read
  again. The next save took it out.
- A table is not saved under the name of another kind of file: a workbook a table was imported from
  could be replaced with that one table.
- A draft that links a record to another record than the table does since, in a field of one link, is
  refused. One of the two links was dropped without a word.
- A draft that changes a record merges in though somebody changed another cell of the record meanwhile.
  It was refused, over the record's time of change (`updatedAt`). The same cell changed on both sides
  is still refused.
- A record's `updatedAt` only goes later. In a shared table a writer whose clock was behind, or an
  undo, put it back, over the changes of others. An undo or a redo there, and a changed link, set it as
  any change does; it kept the time of the change before.
- Text copied from a file with the UTF-8 mark pastes as the same text without it. The mark hid the
  quotes of the first cell, and each line went into one cell.
- An `.ods` workbook with one sheet too large to read is imported without that sheet, as an Excel
  workbook is; it was refused whole.
- The CSV file an agent exports starts with the UTF-8 mark too, as a person's does.
- A chart over a date field groups and names its records as the cells show the dates, and a line goes
  through them in time, in the hour the clocks go back too. It grouped by the text in the file, so one
  day could be two groups.
- A date-time past the year 2100 has the same hour on a dashboard, in the date picker and in the grid.
- Dragging a column's width while somebody else deletes the column no longer fails; the width goes to
  no other column. Nor does dragging a column or a row that is deleted before the button is released, and
  a row stays when the one it was to come before is.
- The document's picture is drawn again when the host brings a font it asked for: the first picture
  stayed without text.

## 0.2.2026122601

- A page of `file.read` and of `record.history` holds no more records than an agent is given of one
  answer, so following `next` reads each one. Of 50 long records an agent got 4, and `next` went on
  from the 50th.
- A refused `cursor`, and the descriptions of `cursor`, say where it is: `next.params.cursor`.
- In the open editor, a host's step that comes from the agent tools takes the parameters
  `table_commands` lists, as it does on the closed file (with the Kition SDK's next editor).
- A dashboard whose widgets have no size the grid can draw opens with them at the default size; it hung
  the window, and with it the whole app.
- The grid view opens in every time zone on Windows and in Chrome again. A browser that counts the
  seconds of an old local time (Istanbul, Shanghai, Paris and many others) showed "The grid could not
  be shown" instead.
- The editor reads the fonts a table's text needs and no others: a table with Chinese 4.9 MB instead of
  12 MB.

## 0.2.6

- Conformance level `agent-ready`: the kit passes KHP's Agent-ready tier.
- A `.ktable` whose content is a host's snapshot (it holds a `version`) is refused as damaged
  instead of being read as a file.
- Importing a CSV or a workbook keeps codes: a column with leading zeros (`00123`), a leading `+`
  or more digits than a number holds becomes a text field; it became a number field, and the zeros
  were lost.
- `file.export` takes `tableId` from an agent by the id the reads answer (`table:…`), and answers it
  that way; it was refused as not found. The table's number is the editor's own form.
- The `fix` of `table.duplicate-primary` sets the records apart when it runs as it is: it gives the
  second and later records their value with a number (`Venue 2`). It named the record with no value.
  Where the primary field is not text there is no fix.
- A change an agent makes for a person is the agent's (`agent:<person>`) in `record.history` and in
  a record's `createdBy`, as a comment's author is; it was the person's.
- The editor's import takes every file the engine reads wherever it is opened from, and says, before
  "Replace current table" runs, that the import deletes the table's records and cannot be undone.
- The descriptions of `file.import` say that an import is not an undo step; they said it was one.

## 0.2.5

- Comments keep the people they mention (`Comment.mentions`, `kdm.CommentMentions`): `comment.add`,
  `comment.reply` and `comment.edit` take `mentions`, and `comment.list` gives them back.
- One comment permission rule by the person's role (KitCommon CM-C12): the editor sets the role
  (`setCommentRole`) and every comment command runs with it; the editor's own Delete rule is gone
  (the panel's default follows the same rule).
- The engine takes in the comments part the host stored (`reconcileComments`): a `.ktable` holds
  its comments, so the part only gives back user ids.

## 0.2.4

- A command refuses a parameter in a form it does not take, naming where it is, what it got and
  what to send, instead of dropping it or reading it as a default: an agent's call is checked
  member by member in the editor too (a field's `type` for `kind`, a button's action, AI settings,
  a choice's colour), a filter tree at any depth (`tableView.setFilterTree`) and each sort or
  grouping entry (`tableView.setSorts`, `tableView.setGroups`).
- Every agent command declares what it answers, member by member.

## 0.2.3

- Check every row after saving and reopening a 100,000-record table.
- The manifest declares KHP 202612. The document format is unchanged.
- If a collaborator takes a cell while you are editing it, the notice shows their assigned color alongside their name.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.

- On SDK stage.19 and Tessera stage.25, Choose… in the export dialog asks for a folder when All
  tables writes more than one file; exporting one table still asks for a file.

- The shared export dialog on SDK stage.18 and Tessera stage.24 lets you name a CSV or Markdown
  export. When you export all tables, each file keeps its table name after the stem you enter.

- The frame provides Table’s File menu on SDK stage.14 and Tessera stage.23. Show history in a
  record’s menu opens its saved edits in the detail drawer. Stopping a multi-table export also
  stops the remaining tables from being read.

- The kit follows KitCommon 1.0, on `@kitionstage/sdk` 0.1.1-stage.12 and kition-sdk `c04eb12`:
  export is the shared export dialog (File ▸ Export…, the top bar's export button, Mod+Shift+E;
  CSV or Markdown, this table or all tables, one file a table), not a drop-down of the kit's own;
  a File menu (Import…, Export…, Properties…) leads the bar's actions; the frame's status bar holds
  the record count. New engine commands: `file.inspect`, `file.properties`, `file.import`;
  `file.render` takes a table by its position as `target.slide`; `file.exportCsv` and
  `file.exportMarkdown` are gone (`file.export` writes both). The record menu's "Add comment", which
  only said comments were coming, is gone until record comments arrive.

- A blank table a person creates starts with 10 empty records to type into: the engine's
  `createBlankDocument` (a host's New table) and the editor's Add table, Blank table (`table.add` with
  `blank`, one undo step). `create`, agents and templates are unchanged.

- The document's tables and dashboards, and the actions to export, add, import and make a table
  from files, sit in the frame's top bar, the tables first: the editor spends no row of its own on
  them and shows no file name (the host's tab names the document).

## 0.1.0

- The first public version of Kition Table.
