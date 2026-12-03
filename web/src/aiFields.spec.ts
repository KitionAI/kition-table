import { describe, expect, it, vi } from 'vitest'
import { engineAIHost } from './aiFields'
import type { EngineTableDataSource } from './dataSource'
import type { HostServices } from './hostRequests'

const HASH = 'f'.repeat(64)

function setup(prepared: unknown, applied: unknown, answer: unknown, unavailable: string | null = null) {
  const command = vi.fn(async (method: string) => (method === 'ai.prepare' ? prepared : applied))
  const read = vi.fn(async () => ({ data: new Uint8Array([1, 2, 3]), mimeType: 'image/png', name: 'a.png' }))
  // The host's asset store: what the kit keeps there, and the reference it answers.
  const kept: Array<{ name: string; mimeType: string; bytes: number[] }> = []
  const addAttachment = vi.fn(async ({ name, mimeType, bytes }: { name: string; mimeType: string; bytes: ArrayBuffer | Uint8Array }) => {
    kept.push({ name, mimeType, bytes: [...new Uint8Array(bytes)] })
    return { url: `kition-asset:${HASH}`, name, mimeType, sizeBytes: bytes.byteLength, sha256: HASH }
  })
  const source = { command, attachments: { read, put: vi.fn() }, addAttachment, attachmentsUnavailable: () => unavailable } as unknown as EngineTableDataSource
  const generate = vi.fn(async () => answer)
  const services: HostServices = { generates: true, acts: () => false, generate, action: vi.fn() } as unknown as HostServices
  return { ai: engineAIHost(source, services), command, read, generate, kept }
}

describe('AI fields over the engine and host/generate', () => {
  it("prepares in the engine, asks the host for the model call with the asset's bytes, and applies the answer", async () => {
    const record = { id: 7, values: { notes: 'done' } }
    const { ai, command, read, generate } = setup(
      {
        fieldId: 3,
        output: 'text',
        model: 'preferred-model',
        requests: [
          {
            recordId: 7,
            messages: [
              { role: 'system', parts: [{ type: 'text', text: 'Summarize.' }] },
              { role: 'user', parts: [{ type: 'text', text: 'A receipt' }, { type: 'image', hash: 'abc', mime: 'image/png' }, { type: 'image', url: 'https://example.com/a.png' }] },
            ],
          },
        ],
        skipped: [],
      },
      { record, field: { id: 3 } },
      { text: 'A summary' },
    )

    const result = await ai.runCell({ documentId: 1, tableId: 2, recordId: 7, fieldId: 3, action: 'text', config: { type: 'text' } as never, force: true })

    expect(result.record).toBe(record)
    expect(command).toHaveBeenNthCalledWith(1, 'ai.prepare', { tableId: 2, fieldId: 3, record_ids: [7], action: 'text', config: { type: 'text' } })
    expect(read).toHaveBeenCalledWith({ documentId: 0, hash: 'abc' })
    expect(generate).toHaveBeenCalledWith({
      purpose: 'ai-field',
      output: 'text',
      model: 'preferred-model',
      messages: [
        { role: 'system', parts: [{ type: 'text', text: 'Summarize.' }] },
        {
          role: 'user',
          parts: [
            { type: 'text', text: 'A receipt' },
            { type: 'image', mime: 'image/png', bytes: new Uint8Array([1, 2, 3]).buffer },
            { type: 'image', url: 'https://example.com/a.png' },
          ],
        },
      ],
    })
    expect(command).toHaveBeenNthCalledWith(2, 'ai.apply', { tableId: 2, fieldId: 3, action: 'text', results: [{ recordId: 7, text: 'A summary' }] })
  })

  it("keeps generated images in the host's asset store and applies their references, one host/generate per image, and a failed generation as the record error", async () => {
    const { ai, command, generate, kept } = setup(
      {
        fieldId: 3,
        output: 'image',
        requests: [
          { recordId: 1, messages: [{ role: 'user', parts: [{ type: 'text', text: 'A cat' }] }] },
          { recordId: 2, messages: [{ role: 'user', parts: [{ type: 'text', text: 'A dog' }] }] },
        ],
        skipped: [],
      },
      { items: [], field: { id: 3 }, accepted: 2, completed: 1, failed: 1, limit: 100 },
      null,
    )
    generate.mockResolvedValueOnce({ image: { mime: 'image/png', bytes: new Uint8Array([104, 105]).buffer } }).mockRejectedValueOnce(new Error('No credits left'))

    await ai.runBatch({ documentId: 1, tableId: 2, fieldId: 3, record_ids: [1, 2], scope: 'column-menu', limit: 100, action: 'image', config: {} as never })

    expect(command).toHaveBeenNthCalledWith(1, 'ai.prepare', { tableId: 2, fieldId: 3, record_ids: [1, 2], limit: 100, action: 'image', config: {} })
    expect(command).toHaveBeenNthCalledWith(2, 'ai.apply', {
      tableId: 2,
      fieldId: 3,
      action: 'image',
      results: [
        { recordId: 1, images: [{ mime: 'image/png', url: `kition-asset:${HASH}`, size: 2 }] },
        { recordId: 2, error: 'No credits left' },
      ],
    })
    expect(kept).toEqual([{ name: 'generated-1', mimeType: 'image/png', bytes: [104, 105] }])
  })

  it('asks the model for no image when the host keeps no assets, and says why on the record', async () => {
    const { ai, command, generate, kept } = setup(
      { fieldId: 3, output: 'image', requests: [{ recordId: 1, messages: [{ role: 'user', parts: [{ type: 'text', text: 'A cat' }] }] }], skipped: [] },
      { items: [], field: { id: 3 }, accepted: 1, completed: 0, failed: 1, limit: 100 },
      null,
      'Files cannot be added here',
    )

    await ai.runBatch({ documentId: 1, tableId: 2, fieldId: 3, record_ids: [1], action: 'image', config: {} as never })

    expect(generate).not.toHaveBeenCalled()
    expect(kept).toEqual([])
    expect(command).toHaveBeenNthCalledWith(2, 'ai.apply', { tableId: 2, fieldId: 3, action: 'image', results: [{ recordId: 1, error: 'Files cannot be added here' }] })
  })

  it('asks the host once per image an image field wants (options.count)', async () => {
    const { ai, command, generate } = setup(
      { fieldId: 3, output: 'image', requests: [{ recordId: 1, messages: [{ role: 'user', parts: [{ type: 'text', text: 'A cat' }] }], options: { count: 2 } }], skipped: [] },
      { items: [], field: { id: 3 }, accepted: 1, completed: 1, failed: 0, limit: 100 },
      null,
    )
    generate.mockResolvedValue({ image: { mime: 'image/png', bytes: new Uint8Array([104, 105]).buffer } })

    await ai.runBatch({ documentId: 1, tableId: 2, fieldId: 3, record_ids: [1], action: 'image', config: {} as never })

    expect(generate).toHaveBeenCalledTimes(2)
    const image = { mime: 'image/png', url: `kition-asset:${HASH}`, size: 2 }
    expect(command).toHaveBeenNthCalledWith(2, 'ai.apply', expect.objectContaining({ results: [{ recordId: 1, images: [image, image] }] }))
  })

  it("names no model of its own: the host runs the person's", async () => {
    const { ai } = setup(null, null, null)
    await expect(ai.resolveRuntimeModel({} as never)).resolves.toBeUndefined()
    await expect(ai.loadModelOptions('text')).resolves.toEqual([])
  })
})
