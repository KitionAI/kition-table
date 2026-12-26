import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { TableCollaboration } from '../../../collaboration'
import type { DataField } from '../../types/dataDocument'
import { aiCellStore, buildCellKey } from '../store/aiCellGenerationStore'
import { TableHostProvider, type TableHost } from '../ports/TableHost'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

import { DataCellDisplay, DataInlineCell } from './TableEditorCells'

let container: HTMLDivElement
let root: Root | null = null

async function mount(node: ReturnType<typeof createElement>) {
  container = document.createElement('div')
  document.body.appendChild(container)
  await act(async () => {
    root = createRoot(container)
    root.render(node)
    await Promise.resolve()
  })
}

async function unmount() {
  await act(async () => {
    root?.unmount()
  })
  root = null
  container?.remove()
}

const attachmentField = {
  id: 9,
  name: 'image',
  title: 'Image',
  kind: 'attachment',
  required: false,
  readonly: false,
  options: {},
  aiConfig: {
    kind: 'imageGeneration',
    enabled: true,
    autoUpdate: false,
    sourceField: 1,
    n: 1,
    quality: 'medium',
    aspectRatio: '1:1',
    resolution: '1K',
  },
} as unknown as DataField

describe('DataCellDisplay attachment+aiConfig', () => {
  beforeEach(async () => {
    await unmount()
    aiCellStore._resetForTests()
  })

  it('shows "Not generated yet" hint when value is empty and idle', async () => {
    await mount(
      createElement(DataCellDisplay, {
        field: attachmentField,
        value: null,
        tableId: 1,
        recordId: 2,
        onPreviewAttachments: () => {},
      } as any),
    )
    expect(container.textContent).toMatch(/Not generated/)
  })

  it('shows spinner when store says pending and value is empty', async () => {
    const key = buildCellKey(1, 2, 9)
    aiCellStore.start(key, 'imageGeneration', new AbortController())
    await mount(
      createElement(DataCellDisplay, {
        field: attachmentField,
        value: null,
        tableId: 1,
        recordId: 2,
        onPreviewAttachments: () => {},
      } as any),
    )
    expect(container.textContent).toMatch(/Generating/)
  })

  it('shows error message when store says error', async () => {
    const key = buildCellKey(1, 2, 9)
    aiCellStore.fail(key, 'rate limit')
    await mount(
      createElement(DataCellDisplay, {
        field: attachmentField,
        value: null,
        tableId: 1,
        recordId: 2,
        onPreviewAttachments: () => {},
      } as any),
    )
    expect(container.textContent).toMatch(/rate limit/)
  })

  it('renders thumbnails when value has attachments and idle', async () => {
    await mount(
      createElement(DataCellDisplay, {
        field: attachmentField,
        value: [{ name: 'a.png', url: '/a.png', mimeType: 'image/png' }] as any,
        tableId: 1,
        recordId: 2,
        onPreviewAttachments: () => {},
      } as any),
    )
    const thumbs = container.querySelectorAll('[data-testid="attachment-thumb"]')
    expect(thumbs.length).toBe(1)
  })

  it('overlays spinner on top of thumbnails when pending and value present', async () => {
    const key = buildCellKey(1, 2, 9)
    aiCellStore.start(key, 'imageGeneration', new AbortController())
    await mount(
      createElement(DataCellDisplay, {
        field: attachmentField,
        value: [{ name: 'a.png', url: '/a.png', mimeType: 'image/png' }] as any,
        tableId: 1,
        recordId: 2,
        onPreviewAttachments: () => {},
      } as any),
    )
    expect(container.textContent).toMatch(/Generating/)
  })
})

describe('DataCellDisplay document links', () => {
  beforeEach(async () => {
    await unmount()
  })

  it('opens a workspace Markdown path instead of an external URL', async () => {
    const onOpenDocument = vi.fn()
    await mount(createElement(DataCellDisplay, {
      field: { ...attachmentField, kind: 'documentLink', name: 'document', aiConfig: null },
      value: 'Mail/Messages/project-update.md',
      onOpenDocument,
    } as any))

    await act(async () => {
      (container.querySelector('button') as HTMLButtonElement).click()
    })
    expect(onOpenDocument).toHaveBeenCalledWith('Mail/Messages/project-update.md')
  })
})

describe('DataInlineCell with an AI field', () => {
  beforeEach(async () => {
    await unmount()
    aiCellStore._resetForTests()
  })

  it('shows the generated images, never a text box that could overwrite them', async () => {
    const onCommit = vi.fn()
    // An app that runs models (`host.ai`): the field's value is generated.
    const host = { ai: {} } as TableHost
    await mount(
      createElement(
        TableHostProvider,
        { value: host },
        createElement(DataInlineCell, {
          field: attachmentField,
          value: [{ name: 'gen.png', url: 'https://test.local/gen.png', mimeType: 'image/png' }] as any,
          documentId: 1,
          tableId: 1,
          recordId: 2,
          onCommit,
        }),
      ),
    )
    const thumb = container.querySelector('[data-testid="attachment-thumb"] img')
    expect(thumb?.getAttribute('src')).toBe('https://test.local/gen.png')
    expect(container.querySelector('input, textarea')).toBeNull()
    expect(onCommit).not.toHaveBeenCalled()
  })

  it('keeps the value editable without a model in the app', async () => {
    await mount(
      createElement(DataInlineCell, {
        field: { ...attachmentField, kind: 'text', aiConfig: { kind: 'textGeneration', enabled: true, autoUpdate: false, prompt: 'Write.' } } as any,
        value: 'A summary',
        documentId: 1,
        tableId: 1,
        recordId: 2,
        onCommit: vi.fn(),
      }),
    )
    expect(container.querySelector('input, textarea')).not.toBeNull()
  })
})

// Case regressions/issue-untouched-field-writes-nothing.
describe('leaving a field of the record panel', () => {
  beforeEach(async () => {
    await unmount()
  })

  /** A live session: the cell is leased while its field has the focus. */
  const live = {
    coordinated: true,
    cell: async () => [],
    withScopes: async (_scopes: unknown, run: () => Promise<unknown>) => run(),
  } as unknown as TableCollaboration
  const show = async (kind: string, value: unknown, collaboration?: TableCollaboration) => {
    const onCommit = vi.fn()
    const field = { id: 3, name: 'cell', title: 'Cell', kind, required: false, readonly: false, options: null } as unknown as DataField
    await mount(createElement(DataInlineCell, { field, value, tableId: 1, recordId: 2, onCommit, collaboration } as any))
    return { onCommit, input: container.querySelector('input, textarea') as HTMLInputElement }
  }
  const focus = (input: HTMLInputElement) => act(async () => {
    input.focus()
    await new Promise((done) => setTimeout(done, 0))
  })
  const type = (input: HTMLInputElement, text: string) => act(async () => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value')!.set!.call(input, text)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })

  it.each([
    ['date', '2026-06-13'],
    ['date', '2026-06-13T18:30:00Z'],
    ['date', '2024/1/3'],
    ['date', 1781375400000],
    ['date', null],
    ['datetime', '2026-06-13T18:30:00.334Z'],
    ['datetime', '2026-07-23T04:14:00Z'],
    ['datetime', '2026-06-13T18:30'],
    ['datetime', '2026-03-08T02:30'],
    ['datetime', 1781375400334],
    ['datetime', 'next week'],
    ['number', 3.5],
    ['number', 'three'],
    ['number', '00123'],
    ['number', null],
    ['text', 'Ada'],
    ['longText', 'one\r\ntwo'],
  ])('writes nothing when nobody changed the %s field that holds %j', async (kind, value) => {
    for (const collaboration of [undefined, live]) {
      const { onCommit, input } = await show(kind, value, collaboration)
      await focus(input)
      await act(async () => input.blur())
      expect(onCommit, collaboration ? 'in a live session' : 'alone').not.toHaveBeenCalled()
      await unmount()
    }
  })

  it.each([
    ['date', '2024/1/3', '2024-01-04', '2024-01-04'],
    ['date', '2026-06-13', '', ''],
    ['datetime', '2026-06-13T18:30:00.334Z', '2026-06-14T09:15:20', new Date('2026-06-14T09:15:20').toISOString()],
    ['number', 'three', '3', '3'],
    ['number', 3.5, '', ''],
  ])('writes what was typed over the %s field that holds %j', async (kind, value, typed, written) => {
    for (const collaboration of [undefined, live]) {
      const { onCommit, input } = await show(kind, value, collaboration)
      await focus(input)
      await type(input, typed)
      await act(async () => input.blur())
      expect(onCommit.mock.calls.map(([next]) => next), collaboration ? 'in a live session' : 'alone').toEqual([written])
      await unmount()
    }
  })
})

describe('a button field in the record panel', () => {
  const button = (url: string) => ({ id: 12, name: 'go', title: 'Go', kind: 'button', required: false, readonly: false, options: { label: 'Go', action: { kind: 'openUrl', url } } }) as unknown as DataField
  const show = (url: string) => mount(createElement(DataInlineCell, { field: button(url), value: null, tableId: 1, recordId: 2, onCommit: () => {} } as any))

  it('opens a web or mail address, and no other address a file brings', async () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    try {
      for (const url of ['https://kition.ai/a', 'mailto:ada@example.com']) {
        await show(url)
        await act(async () => container.querySelector('button')!.click())
        expect(open).toHaveBeenLastCalledWith(url, '_blank', 'noopener,noreferrer')
        await unmount()
      }
      open.mockClear()
      for (const url of ['javascript:alert(1)', 'file:///etc/hosts', 'someapp://run', 'data:text/html,x', '']) {
        await show(url)
        expect(container.textContent).toBe('Go')
        await act(async () => container.querySelector('button')?.click())
        await unmount()
      }
      expect(open).not.toHaveBeenCalled()
    } finally {
      open.mockRestore()
    }
  })
})
