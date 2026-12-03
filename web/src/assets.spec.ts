// Attachments are assets the host keeps (Kit UI protocol 7k): adding one puts its bytes in the
// host's store (`asset.put`) and the cell names them as `kition-asset:<sha256>`; showing one reads
// them back (`asset.get`); a host that keeps no assets refuses every attachment with the person's
// notice; the engine is never asked to hold the bytes.
import { createHash } from 'node:crypto'
import { describe, expect, it, vi } from 'vitest'
import { AttachmentsUnavailableError, keepAttachment, keepsAttachments, readAttachment } from './assets'
import { createWorkerTableDataSource, type TableEngineAccess } from './dataSource'
import { memoryAssetHost } from './test/assetHost'

const BYTES = new Uint8Array([137, 80, 78, 71, 1, 2, 3])
const HASH = createHash('sha256').update(BYTES).digest('hex')

/** An engine that answers nothing: what the data source asks of it is recorded. */
function engine() {
  const run = vi.fn(async (command: string) => JSON.stringify({ result: { command }, change: null }))
  const access: TableEngineAccess = { run, invoke: vi.fn(), revision: () => 0 }
  return { access, run }
}

describe('keepAttachment', () => {
  it("puts the bytes in the host's store and answers the value a cell holds", async () => {
    const { assets, puts, store } = memoryAssetHost()
    const value = await keepAttachment(assets, { name: ' cat.png ', mimeType: 'image/png', bytes: BYTES })
    expect(value).toEqual({ url: `kition-asset:${HASH}`, name: 'cat.png', mimeType: 'image/png', sizeBytes: BYTES.length, sha256: HASH })
    expect(puts).toEqual([{ hash: HASH, mime: 'image/png', name: 'cat.png' }])
    expect(new Uint8Array(store.get(HASH)!.bytes)).toEqual(BYTES)
    // An unnamed file of no type is an attachment of bytes.
    const plain = await keepAttachment(assets, { name: '', mimeType: '', bytes: BYTES.buffer })
    expect(plain).toMatchObject({ url: `kition-asset:${HASH}`, name: 'attachment', mimeType: 'application/octet-stream' })
  })

  it('refuses every file when the host keeps no assets, with the notice, and empty bytes', async () => {
    const none = memoryAssetHost({ keeps: false })
    expect(keepsAttachments(none.assets)).toBe(false)
    expect(keepsAttachments(undefined)).toBe(false)
    const refused = keepAttachment(none.assets, { name: 'cat.png', mimeType: 'image/png', bytes: BYTES })
    await expect(refused).rejects.toBeInstanceOf(AttachmentsUnavailableError)
    await expect(refused).rejects.toThrow('Files cannot be added here: this app keeps no attachments')
    expect(none.puts).toEqual([])
    await expect(keepAttachment(undefined, { name: 'cat.png', mimeType: 'image/png', bytes: BYTES })).rejects.toBeInstanceOf(AttachmentsUnavailableError)
    await expect(keepAttachment(memoryAssetHost().assets, { name: 'e.png', mimeType: 'image/png', bytes: new Uint8Array() })).rejects.toThrow('Attachment content is empty')
  })
})

describe('readAttachment', () => {
  it("reads an asset's bytes from the host, and refuses one the host does not have", async () => {
    const { assets } = memoryAssetHost()
    await keepAttachment(assets, { name: 'cat.png', mimeType: 'image/png', bytes: BYTES })
    const read = await readAttachment(assets, HASH)
    expect(read.data).toEqual(BYTES)
    expect(read.mimeType).toBe('image/png')
    await expect(readAttachment(assets, 'b'.repeat(64))).rejects.toThrow('Attachment does not exist')
    await expect(readAttachment(memoryAssetHost({ keeps: false }).assets, HASH)).rejects.toThrow('Attachment does not exist')
  })
})

describe("the data source's attachments", () => {
  it("upload into the host's store and read from it, never through the engine", async () => {
    const { access, run } = engine()
    const { assets, puts } = memoryAssetHost()
    const source = createWorkerTableDataSource(access, 'Table.ktable', {}, assets)
    expect(source.attachmentsUnavailable()).toBeNull()
    const file = new File([BYTES], 'cat.png', { type: 'image/png' })
    const value = await source.attachments!.put({ documentId: 1, tableId: 2, file })
    expect(value).toEqual({ url: `kition-asset:${HASH}`, name: 'cat.png', mimeType: 'image/png', sizeBytes: BYTES.length, sha256: HASH })
    expect(puts).toHaveLength(1)
    const read = await source.attachments!.read({ documentId: 1, hash: HASH })
    expect(read.data).toEqual(BYTES)
    const added = await source.addAttachment({ name: 'generated-1', mimeType: 'image/png', bytes: BYTES })
    expect(added.url).toBe(`kition-asset:${HASH}`)
    expect(run).not.toHaveBeenCalled()
  })

  it('refuse an upload when the host keeps no assets, with the notice', async () => {
    const { access, run } = engine()
    const { assets } = memoryAssetHost({ keeps: false })
    const source = createWorkerTableDataSource(access, 'Table.ktable', {}, assets)
    expect(source.attachmentsUnavailable()).toBe(assets.unavailable)
    const file = new File([BYTES], 'cat.png', { type: 'image/png' })
    await expect(source.attachments!.put({ documentId: 1, tableId: 2, file })).rejects.toThrow(assets.unavailable)
    await expect(source.attachments!.read({ documentId: 1, hash: HASH })).rejects.toThrow('Attachment does not exist')
    expect(run).not.toHaveBeenCalled()
    // Without the host's assets at all, the same.
    expect(createWorkerTableDataSource(access, 'Table.ktable').attachmentsUnavailable()).toBe('This app keeps no attachments')
  })
})
