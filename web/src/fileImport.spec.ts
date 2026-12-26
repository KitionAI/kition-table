import { describe, expect, it, vi } from 'vitest'
import type { EngineTableDataSource } from './dataSource'
import { engineFileImport } from './fileImport'

const preview = {
  importToken: 'token-1',
  source: { kind: 'upload', uploadName: 'issues.csv' },
  format: 'csv',
  rowCount: 2,
  fieldCount: 2,
  fields: [
    { index: 0, title: 'Title', kind: 'text', nullable: false, sampleValues: ['A'] },
    { index: 1, title: 'Points', kind: 'number', nullable: true, sampleValues: [3] },
  ],
  sampleRows: [['A', 3]],
  warnings: [],
  sheets: [],
}

function setup() {
  const result = { tableId: 9, rowsTotal: 2, rowsCreated: 2, rowsUpdated: 0, rowsSkipped: 0, fieldsCreated: 2, fieldsUpdated: 0, warnings: [] }
  const command = vi.fn(async (method: string) => (method === 'file.previewImport' ? preview : result))
  return { importer: engineFileImport({ command } as unknown as EngineTableDataSource), command, result }
}

describe('file import through the engine', () => {
  it('previews with the contract request plus the file, then runs into a new table of the document', async () => {
    const { importer, command, result } = setup()
    const file = new File(['Title,Points\nA,3\n'], 'issues.csv', { type: 'text/csv' })

    const prepared = await importer.prepare(file, { sheet: 'Sheet1' })
    expect(prepared.preview.importToken).toBe('token-1')
    expect(command).toHaveBeenNthCalledWith(1, 'file.previewImport', {
      source: { kind: 'upload', uploadName: 'issues.csv' },
      sheet: 'Sheet1',
      fileName: 'issues.csv',
      content: btoa('Title,Points\nA,3\n'),
    })

    const done = await importer.execute({ fieldTypes: ['longText'], prepared, target: { kind: 'newTable', documentId: 4, tableTitle: 'Issues' }, writeMode: 'replace' })
    expect(done.result).toBe(result)
    expect(command).toHaveBeenNthCalledWith(2, 'file.runImport', {
      importToken: 'token-1',
      target: { kind: 'newTable', documentId: 4, tableTitle: 'Issues' },
      writeMode: 'append',
      schemaMode: 'auto',
      fieldOverrides: [
        { index: 0, title: 'Title', kind: 'longText', options: undefined },
        { index: 1, title: 'Points', kind: 'number', options: undefined },
      ],
      fileName: 'issues.csv',
      content: btoa('Title,Points\nA,3\n'),
    })
  })

  it('writes into an open table with the chosen write mode', async () => {
    const { importer, command } = setup()
    const file = new File(['a'], 'rows.tsv')
    const prepared = await importer.prepare(file)
    await importer.execute({ fieldTypes: [], prepared, target: { kind: 'existingTable', documentId: 4, table: { id: 2 } as never }, writeMode: 'replace' })
    expect(command).toHaveBeenLastCalledWith('file.runImport', expect.objectContaining({
      target: { kind: 'existingTable', documentId: 4, tableId: 2 },
      writeMode: 'replace',
    }))
  })

  /** Imports with Append into table 2 of document 4, whose records `list` answers. */
  async function append(list: (params: { limit?: number; offset?: number }) => Promise<unknown>) {
    const result = { tableId: 2 }
    const command = vi.fn(async (method: string, _params?: Record<string, unknown>) => (method === 'file.previewImport' ? preview : result))
    const importer = engineFileImport({ command, records: { list } } as unknown as EngineTableDataSource)
    const prepared = await importer.prepare(new File(['Title,Points\nA,3\n'], 'rows.csv'))
    await importer.execute({ fieldTypes: [], prepared, target: { kind: 'existingTable', documentId: 4, table: { id: 2 } as never }, writeMode: 'append' })
    const [method, request] = command.mock.calls.at(-1) ?? []
    expect(method).toBe('file.runImport')
    expect(request).toMatchObject({ target: { kind: 'existingTable', documentId: 4, tableId: 2 }, writeMode: 'append' })
    return request?.schemaMode
  }

  it('Append keeps the fields and the records of a table that holds anything', async () => {
    // A new document's table, its fields named as they came, with one record typed into it.
    const typed = [{ order: 1, values: {} }, { order: 2, values: { title: 'Ada', notes: '' } }]
    expect(await append(async () => ({ items: typed, total: 2 }))).toBe('preserve')
    // The record that holds something is past the first page. Deleted ones left a gap before it:
    // a page starts after a place, not after so many records.
    const long = Array.from({ length: 1200 }, (_, index) => ({ order: index < 300 ? index + 1 : index + 2001, values: index === 1100 ? { notes: 'x' } : { title: ' ', status: null, tags: [] } }))
    const paged = vi.fn(async ({ limit = 0, offset = 0 }: { limit?: number; offset?: number }) => ({ items: long.filter(({ order }) => order > offset).slice(0, limit), total: long.length }))
    expect(await append(paged)).toBe('preserve')
    expect(paged.mock.calls.map(([params]) => params.offset)).toEqual([0, 2500, 3000])
    // An engine that answers the same page again never says that the rest is empty.
    const stuck = vi.fn(async () => ({ items: long.slice(0, 500).map((record) => ({ ...record, order: 0 })), total: long.length }))
    expect(await append(stuck)).toBe('preserve')
    expect(stuck).toHaveBeenCalledTimes(1)
    // Records that cannot be read may hold something.
    expect(await append(async () => Promise.reject(new Error('The table is not open.')))).toBe('preserve')
  })

  it('Append into a table of empty records lets it take the columns of the file', async () => {
    expect(await append(async () => ({ items: [], total: 0 }))).toBe('auto')
    const blank = vi.fn(async () => ({ items: [{ order: 1, values: {} }, { order: 7, values: { title: null } }], total: 2 }))
    expect(await append(blank)).toBe('auto')
    expect(blank, 'a page that is not full is the last').toHaveBeenCalledTimes(1)
  })

  it('runs the sheet the preview showed', async () => {
    const { importer, command } = setup()
    command.mockImplementationOnce(async () => ({ ...preview, format: 'xlsx', selectedSheet: 'Q2' }) as never)
    const prepared = await importer.prepare(new File(['x'], 'quarters.xlsx'), { sheet: 'Q2' })
    await importer.execute({ fieldTypes: [], prepared, target: { kind: 'newTable', documentId: 4, tableTitle: 'Q2' }, writeMode: 'append' })
    expect(command).toHaveBeenLastCalledWith('file.runImport', expect.objectContaining({ importToken: 'token-1', sheet: 'Q2' }))
  })

  it('sends legacy XLS and OpenDocument workbooks to the engine, which reads them', async () => {
    const { importer, command } = setup()
    for (const name of ['old.xls', 'budget.ods', 'macros.xlsm']) {
      await importer.prepare(new File(['x'], name))
      expect(command).toHaveBeenLastCalledWith('file.previewImport', expect.objectContaining({ fileName: name, source: { kind: 'upload', uploadName: name } }))
    }
  })
})
