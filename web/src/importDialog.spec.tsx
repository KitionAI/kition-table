// Importing a spreadsheet in the editor: File ▸ Import… offers every kind of file a drop on the
// table takes, and the import dialog says before Replace current table runs that it deletes the
// table's records, which Undo brings back.
import { act, createElement, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@kition/base/editor', async (importOriginal) => ({ ...(await importOriginal<Record<string, unknown>>()), useKitEditor: () => ({ opens: () => () => undefined }) }))

import type { DataTable } from './editor'
import { TableFileImportDialog } from './editor/table/components/TableFileImportDialog'
import { IMPORT_EXTENSIONS } from './editor/table/lib/importFiles'
import { TableHostProvider, type TableHost } from './editor/table/ports/TableHost'
import { TableActions, TableBar } from './TableTabs'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let container: HTMLDivElement
let root: Root | null = null

beforeEach(() => {
  container = document.createElement('div')
  document.body.appendChild(container)
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  container.remove()
  vi.clearAllMocks()
})

const byTestId = (id: string) => document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null

async function mount(node: ReactNode) {
  await act(async () => {
    root = createRoot(container)
    root.render(node)
    await Promise.resolve()
  })
}

describe('File ▸ Import…', () => {
  it('offers every kind of file the table imports', async () => {
    const bar = { tables: [], dashboards: [], shown: null, onSelect: vi.fn(), source: {}, readOnly: false, documentPath: 'T.ktable', commands: {} }
    await mount(createElement(TableBar, bar as never, createElement(TableActions)))
    const accept = (byTestId('table-import-input') as HTMLInputElement).accept.split(',')
    expect(accept.filter((kind) => kind.startsWith('.'))).toEqual(IMPORT_EXTENSIONS.map((extension) => `.${extension}`))
  })
})

describe('the import dialog', () => {
  const file = new File(['Item,Cost\nRent,1200\n'], 'costs.csv', { type: 'text/csv' })
  const preview = { fields: [{ index: 0, title: 'Item', kind: 'text', nullable: false, sampleValues: ['Rent'] }], sheets: [], warnings: [], format: 'csv', rowCount: 1, fieldCount: 1, selectedSheet: '' }

  function dialog(target: unknown, prepare: (file: File, options: { sheet?: string }) => Promise<unknown> = async () => ({ file, preview })) {
    const execute = vi.fn(async () => ({ result: {} }))
    const host = { fileImport: { prepare, execute } } as unknown as TableHost
    return { execute, node: createElement(TableHostProvider, { value: host }, createElement(TableFileImportDialog, { file, open: true, onOpenChange: vi.fn(), onCompleted: vi.fn(), target: target as never })) }
  }

  const warning = () => byTestId('table-import-replace-warning')

  it('says before Replace current table runs that the records are deleted and Undo brings them back', async () => {
    const { node, execute } = dialog({ kind: 'existingTable', documentId: 1, table: { id: 1, title: 'Budget' } as DataTable })
    await mount(node)
    expect(warning(), 'nothing to warn of while the rows are added').toBeNull()
    const select = byTestId('table-import-write-mode') as HTMLSelectElement
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(select, 'replace')
      select.dispatchEvent(new Event('change', { bubbles: true }))
      await Promise.resolve()
    })
    expect(warning()?.textContent).toBe('This deletes every record in “Budget”, then adds the rows of the file. Undo brings the records back.')
    expect(execute).not.toHaveBeenCalled()
  })

  it('lets another sheet be chosen when the one shown is too large to read', async () => {
    const sheets = [{ name: 'Stray', index: 0, hidden: false, rowCount: 600_000, fieldCount: 10 }, { name: 'Data', index: 1, hidden: false, rowCount: 1, fieldCount: 1 }]
    const prepare = vi.fn(async (_file: File, { sheet }: { sheet?: string }) => ({
      file,
      preview: sheet === 'Data'
        ? { ...preview, sheets, selectedSheet: 'Data' }
        : { ...preview, fields: [], fieldCount: 0, rowCount: 0, sheets, selectedSheet: 'Stray', warnings: [{ code: 'sheet_too_large', message: 'The sheet "Stray" is too large to import.', severity: 'error' }] },
    }))
    await mount(dialog({ kind: 'newTable', documentId: 1 }, prepare).node)
    const modal = byTestId('table-import-dialog')!
    const run = () => [...modal.querySelectorAll('button')].find((button) => button.textContent === 'Import') as HTMLButtonElement
    expect(modal.textContent).toContain('The sheet "Stray" is too large to import.')
    expect(modal.querySelector('table'), 'no fields to map').toBeNull()
    expect(run().disabled).toBe(true)
    const select = [...modal.querySelectorAll('select')].find((each) => each.value === 'Stray') as HTMLSelectElement
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(select, 'Data')
      select.dispatchEvent(new Event('change', { bubbles: true }))
      await Promise.resolve()
    })
    expect(prepare).toHaveBeenLastCalledWith(file, { sheet: 'Data' })
    expect(modal.querySelector('table')).not.toBeNull()
    expect(run().disabled).toBe(false)
  })

  // Case regressions/issue-import-far-cell.
  it('marks a sheet that cannot be imported and says why while another one is shown', async () => {
    const sheets = [{ name: 'Data', index: 0, hidden: false, rowCount: 1, fieldCount: 1 }, { name: 'Stray', index: 1, hidden: false, rowCount: 600_000, fieldCount: 10 }]
    const reason = 'The sheet "Stray" is too large to import.'
    const prepare = vi.fn(async () => ({ file, preview: { ...preview, sheets, selectedSheet: 'Data', unreadSheets: [{ name: 'Stray', message: reason }] } }))
    await mount(dialog({ kind: 'newTable', documentId: 1 }, prepare).node)
    const modal = byTestId('table-import-dialog')!
    const select = [...modal.querySelectorAll('select')].find((each) => each.value === 'Data') as HTMLSelectElement
    expect([...select.options].map((option) => option.textContent)).toEqual(['Data (1 rows)', 'Stray (cannot be imported)'])
    expect(byTestId('table-import-sheet-unread')?.textContent).toBe(reason)
  })

  // Case regressions/issue-import-empty-first-sheet.
  it('says that the first sheet is empty and lets a sheet that is shown be chosen', async () => {
    const sheets = [
      { name: 'Cover', index: 0, hidden: false, rowCount: 0, fieldCount: 0 },
      { name: 'Lists', index: 1, hidden: true, rowCount: 3, fieldCount: 1 },
      { name: 'Data', index: 2, hidden: false, rowCount: 1, fieldCount: 1 },
    ]
    const empty = 'The sheet "Cover" is empty. Import another sheet of the workbook, such as "Data".'
    const prepare = vi.fn(async (_file: File, { sheet }: { sheet?: string }) => ({
      file,
      preview: sheet === 'Data'
        ? { ...preview, sheets, selectedSheet: 'Data' }
        : { ...preview, fields: [], fieldCount: 0, rowCount: 0, sheets, selectedSheet: 'Cover', warnings: [{ code: 'sheet_empty', message: empty, severity: 'error' }] },
    }))
    const { node, execute } = dialog({ kind: 'newTable', documentId: 1 }, prepare)
    await mount(node)
    const modal = byTestId('table-import-dialog')!
    const run = () => [...modal.querySelectorAll('button')].find((button) => button.textContent === 'Import') as HTMLButtonElement
    expect(modal.textContent).toContain(empty)
    expect(modal.querySelector('table'), 'no fields to map').toBeNull()
    expect(run().disabled).toBe(true)
    const select = [...modal.querySelectorAll('select')].find((each) => each.value === 'Cover') as HTMLSelectElement
    expect([...select.options].map((option) => option.value)).toEqual(['Cover', 'Data'])
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(select, 'Data')
      select.dispatchEvent(new Event('change', { bubbles: true }))
      await Promise.resolve()
    })
    expect(modal.textContent).not.toContain(empty)
    expect(run().disabled).toBe(false)
    await act(async () => {
      run().click()
      await Promise.resolve()
    })
    expect(execute).toHaveBeenCalledWith(expect.objectContaining({ prepared: expect.objectContaining({ preview: expect.objectContaining({ selectedSheet: 'Data' }) }) }))
  })

  // Case regressions/issue-import-checkbox-words.
  it('tells what only the run noticed once the import is done, and not again what the preview said', async () => {
    const decoded = { code: 'decoded_text', message: 'The file is not UTF-8.', severity: 'warning' }
    const unread = { code: 'checkbox_unread', message: '2 cells of the checkbox field "Listed" say neither yes nor no.', severity: 'warning' }
    const notify = { success: vi.fn(), error: vi.fn(), dismiss: vi.fn() }
    const [execute, onOpenChange] = [vi.fn(), vi.fn()]
    const host = { notify, fileImport: { prepare: async () => ({ file, preview: { ...preview, warnings: [decoded] } }), execute } } as unknown as TableHost
    await mount(createElement(TableHostProvider, { value: host }, createElement(TableFileImportDialog, { file, open: true, onOpenChange, onCompleted: vi.fn(), target: { kind: 'newTable', documentId: 1 } })))
    const run = async (warnings: unknown[]) => {
      execute.mockResolvedValueOnce({ result: { warnings } })
      await act(async () => {
        ;[...byTestId('table-import-dialog')!.querySelectorAll('button')].find((button) => button.textContent === 'Import')!.click()
        await Promise.resolve()
      })
      expect(onOpenChange).toHaveBeenLastCalledWith(false)
    }
    await run([decoded])
    expect(notify.error).not.toHaveBeenCalled()
    await run([decoded, unread])
    expect(notify.error).toHaveBeenCalledExactlyOnceWith('Import warnings', { description: unread.message })
  })

  it('has nothing to warn of when the file becomes a new table', async () => {
    await mount(dialog({ kind: 'newTable', documentId: 1 }).node)
    expect(byTestId('table-import-new-title')).not.toBeNull()
    expect(warning()).toBeNull()
  })
})
