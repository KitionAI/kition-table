import type { DataDocument, DataFieldSeed, DataViewSeed, TableDataSource } from './editor'

/** A blank table's fields and view; the engine gives it its empty records (`blank`). */
export const BLANK_TABLE_FIELDS: DataFieldSeed[] = [
  { title: 'Title', kind: 'text', primary: true, required: false },
  { title: 'Status', kind: 'singleSelect', required: false, options: { choices: ['Not started', 'In progress', 'Done'] } },
  { title: 'Notes', kind: 'longText', required: false },
]
export const BLANK_TABLE_VIEWS: DataViewSeed[] = [{ title: 'Grid view', kind: 'grid' }]

/** `title`, or `title 2`, `title 3`… when the document already has a table of that title. */
function unusedTitle(title: string, taken: Set<string>) {
  let candidate = title
  for (let next = 2; taken.has(candidate); next += 1) candidate = `${title} ${next}`
  return candidate
}

/**
 * Adds a blank table to the open document, which the engine makes with its empty records ready to
 * type into (`BLANK_TABLE_RECORDS`), in one step. Answers the id of the table to show.
 */
export async function addBlankTable(source: TableDataSource, document: DataDocument): Promise<number> {
  const titles = new Set((document.tables || []).map((table) => table.title))
  const table = await source.tables.create({ documentId: document.id, title: unusedTitle('Table', titles), fields: BLANK_TABLE_FIELDS, views: BLANK_TABLE_VIEWS, blank: true })
  return table.id
}
