import { act, createElement, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { DataAttachment } from '../../types/dataDocument'
import { AttachmentCell } from '../components/AttachmentCell'
import { assetHashOfURL, assetURL } from '../lib/assetAttachments'
import { findImageLikeString, normalizeAttachmentValue } from '../lib/tableEditorShared'
import { TableAssetScope, useTableAssetDocument } from './TableAssetScope'
import { TableDataSourceProvider, type TableDataSource } from './TableDataSource'
import { resolveTableFileURL, TableHostProvider, useTableHost, type TableHost } from './TableHost'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const HASH = 'a'.repeat(64)
const ASSET = assetURL(HASH)
const OLD_PATH = '/workspace-files/.kition/assets/sha256/ab/old.png'

let container: HTMLDivElement
let root: Root | null = null
let probe: TableHost = {}

async function mount(node: ReactNode) {
  container = document.createElement('div')
  document.body.appendChild(container)
  await act(async () => {
    root = createRoot(container)
    root.render(node)
    await Promise.resolve()
  })
}

async function flush() {
  await act(async () => {
    for (let index = 0; index < 5; index += 1) await Promise.resolve()
  })
}

/** Shows what the scoped host resolves the asset and a path attachment to. */
function Probe({ documentId }: { documentId: number | null }) {
  useTableAssetDocument(documentId)
  probe = useTableHost()
  return createElement(
    'span',
    null,
    createElement('i', { 'data-testid': 'asset' }, resolveTableFileURL(probe, ASSET)),
    createElement('i', { 'data-testid': 'path' }, resolveTableFileURL(probe, OLD_PATH)),
  )
}

function text(testId: string) {
  return container.querySelector(`[data-testid="${testId}"]`)?.textContent ?? null
}

function dataSource(attachments?: TableDataSource['attachments']) {
  return { attachments } as unknown as TableDataSource
}

function tree(source: TableDataSource, host: TableHost, documentId: number | null, child?: ReactNode) {
  return createElement(
    TableDataSourceProvider,
    { value: source },
    createElement(
      TableHostProvider,
      { value: host },
      createElement(TableAssetScope, null, createElement(Probe, { documentId }), child),
    ),
  )
}

describe('assetHashOfURL', () => {
  it('reads the hash of a kition-asset reference only', () => {
    expect(assetHashOfURL(ASSET)).toBe(HASH)
    expect(assetHashOfURL(` ${ASSET} `)).toBe(HASH)
    expect(assetHashOfURL(`kition-blob:${HASH}`)).toBeNull()
    expect(assetHashOfURL('kition-asset:abc')).toBeNull()
    expect(assetHashOfURL(`kition-asset:${'A'.repeat(64)}`)).toBeNull()
    expect(assetHashOfURL(42)).toBeNull()
  })
})

describe('TableAssetScope', () => {
  const createObjectURL = vi.fn(() => 'blob:http://localhost/1')
  const revokeObjectURL = vi.fn()

  beforeEach(() => {
    Object.assign(URL, { createObjectURL, revokeObjectURL })
  })

  afterEach(async () => {
    await act(async () => {
      root?.unmount()
    })
    root = null
    container?.remove()
    vi.clearAllMocks()
  })

  it('makes object URLs from the bytes the data source reads from the host, and frees them after', async () => {
    const read = vi.fn(async () => ({ data: new Uint8Array([1, 2, 3]), mimeType: 'image/png', name: '' }))
    const host: TableHost = { resolveFileURL: (url) => `resolved:${url}` }
    await mount(tree(dataSource({ read, put: vi.fn() }), host, 7))
    await flush()
    expect(read).toHaveBeenCalledWith({ documentId: 7, hash: HASH })
    expect(read).toHaveBeenCalledTimes(1)
    expect(text('asset')).toBe('blob:http://localhost/1')
    expect(createObjectURL).toHaveBeenCalledTimes(1)
    // Path attachments resolve with the app's resolver.
    expect(text('path')).toBe(`resolved:${OLD_PATH}`)
    await act(async () => {
      root?.unmount()
    })
    root = null
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:http://localhost/1')
  })

  it('reads nothing for a url that names no asset', async () => {
    const read = vi.fn()
    await mount(tree(dataSource({ read, put: vi.fn() }), {}, 7))
    await flush()
    expect(resolveTableFileURL(probe, `kition-blob:${HASH}`)).toBe('')
    expect(resolveTableFileURL(probe, 'https://example.com/a.png')).toBe('https://example.com/a.png')
    // Without an app resolver, a path attachment needs a URL that loads by itself.
    expect(text('path')).toBe('')
    expect(read).toHaveBeenCalledTimes(1)
    expect(read).toHaveBeenCalledWith({ documentId: 7, hash: HASH })
  })

  it('resolves nothing before the document is known, or when the asset cannot be read', async () => {
    const read = vi.fn(async () => {
      throw new Error('missing')
    })
    await mount(tree(dataSource({ read, put: vi.fn() }), {}, null))
    await flush()
    expect(text('asset')).toBe('')
    expect(read).not.toHaveBeenCalled()
    await act(async () => {
      root?.render(tree(dataSource({ read, put: vi.fn() }), {}, 7))
    })
    await flush()
    expect(read).toHaveBeenCalledTimes(1)
    expect(text('asset')).toBe('')
  })

  it("uploads through the app, or else through the data source's attachments.put", async () => {
    const stored: DataAttachment = { name: 'a.png', url: ASSET, mimeType: 'image/png' }
    const put = vi.fn(async () => stored)
    const file = new File([new Uint8Array([1])], 'a.png', { type: 'image/png' })
    await mount(tree(dataSource({ read: vi.fn(), put }), {}, 7))
    await expect(probe.uploadAttachment?.({ documentId: 7, tableId: 2, file })).resolves.toBe(stored)
    expect(put).toHaveBeenCalledWith({ documentId: 7, tableId: 2, file })

    const own = vi.fn(async () => stored)
    await act(async () => {
      root?.render(tree(dataSource({ read: vi.fn(), put }), { uploadAttachment: own }, 7))
    })
    await probe.uploadAttachment?.({ documentId: 7, tableId: 2, file })
    expect(own).toHaveBeenCalledTimes(1)
    expect(put).toHaveBeenCalledTimes(1)

    await act(async () => {
      root?.render(tree(dataSource(undefined), {}, 7))
    })
    expect(probe.uploadAttachment).toBeUndefined()
  })

  it('shows an image asset attachment as a thumbnail once its bytes are read', async () => {
    const read = vi.fn(async () => ({ data: new Uint8Array([1]), mimeType: 'image/png', name: '' }))
    const attachments = normalizeAttachmentValue([{ url: ASSET, name: 'a.png', mimeType: 'image/png', sizeBytes: 1, sha256: HASH }])
    expect(attachments[0].url).toBe(ASSET)
    await mount(tree(dataSource({ read, put: vi.fn() }), {}, 7, createElement(AttachmentCell, { attachments, onPreview: vi.fn() })))
    await flush()
    const image = container.querySelector<HTMLImageElement>('[data-testid="attachment-thumb"] img')
    expect(image?.getAttribute('src')).toBe('blob:http://localhost/1')
  })
})

describe('findImageLikeString', () => {
  it('takes an asset attachment for an image only when its type says so', () => {
    expect(findImageLikeString({ url: ASSET, mimeType: 'image/png' })).toBe(ASSET)
    expect(findImageLikeString({ url: ASSET, mimeType: 'application/pdf' })).toBe('')
    expect(findImageLikeString({ url: ASSET })).toBe('')
  })
})
