// Importing a spreadsheet in the editor: File ▸ Import… offers every kind of file a drop on the
// table takes, and the import dialog says before Replace current table runs that it deletes the
// table's records for good.
import { act, createElement, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@kition/sdk/editor', async (importOriginal) => ({ ...(await importOriginal<Record<string, unknown>>()), useKitEditor: () => ({ opens: () => () => undefined }) }))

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

  function dialog(target: unknown) {
    const execute = vi.fn(async () => ({ result: {} }))
    const host = { fileImport: { prepare: async () => ({ file, preview }), execute } } as unknown as TableHost
    return { execute, node: createElement(TableHostProvider, { value: host }, createElement(TableFileImportDialog, { file, open: true, onOpenChange: vi.fn(), onCompleted: vi.fn(), target: target as never })) }
  }

  const warning = () => byTestId('table-import-replace-warning')

  it('says before Replace current table runs that the records are deleted and cannot come back by Undo', async () => {
    const { node, execute } = dialog({ kind: 'existingTable', documentId: 1, table: { id: 1, title: 'Budget' } as DataTable })
    await mount(node)
    expect(warning(), 'nothing to warn of while the rows are added').toBeNull()
    const select = byTestId('table-import-write-mode') as HTMLSelectElement
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!.call(select, 'replace')
      select.dispatchEvent(new Event('change', { bubbles: true }))
      await Promise.resolve()
    })
    expect(warning()?.textContent).toBe('This deletes every record in “Budget”, then adds the rows of the file. It cannot be undone.')
    expect(execute).not.toHaveBeenCalled()
  })

  it('has nothing to warn of when the file becomes a new table', async () => {
    await mount(dialog({ kind: 'newTable', documentId: 1 }).node)
    expect(byTestId('table-import-new-title')).not.toBeNull()
    expect(warning()).toBeNull()
  })
})
