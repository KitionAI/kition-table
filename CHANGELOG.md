# Changelog

Changes to Kition Table, newest first. A version is the `version` in `kit.json`.

## Unreleased

- A blank table a person creates starts with 10 empty records to type into: the engine's
  `createBlankDocument` (a host's New table) and the editor's Add table, Blank table (`table.add` with
  `blank`, one undo step). `create`, agents and templates are unchanged.

- The document's tables and dashboards, and the actions to export, add, import and make a table
  from files, sit in the frame's top bar, the tables first: the editor spends no row of its own on
  them and shows no file name (the host's tab names the document).

## 0.1.0

- The first public version of Kition Table.
