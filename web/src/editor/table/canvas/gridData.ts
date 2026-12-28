/**
 * What the grid edits through: the table's fields, the records it touches, and
 * the engine's commands. The grid holds no records: a write first reads just the records it acts
 * on (`gridRecords`), then sends the engine's own commands (`transact` with `cells.set`,
 * `records.create`, `records.move`, `fields.move`; `tableView.setField`; `tableView.setConfig`), so
 * undo, collaboration and the agent's receipts are what they always were. A clear of many records
 * (a whole column) hands the engine the records' ids (`gridClear`), which writes the same one
 * `cells.set` without the page reading the records. Uploads go through the host's or the kit's
 * path for attachments (`attachment.add`).
 *
 * `engineData` is the implementation over the kit's engine (`KitEngine.invoke`), for the
 * development page; the editor's is `editorData`, over its data source.
 */
import type { KitEngine } from '@kition/base/editor'
import type { AnyAIConfig } from '../../types/aiConfig'
import type { DataAttachment, DataField, DataRecordValue } from '../../types/dataDocument'
import type { TableOp } from '../ports/TableDataSource'

/** A record as the grid reads it to edit: its id, its row key (what writes name) and values by field name. */
export type GridRecord = { id: number; rowKey: string; values: Record<string, DataRecordValue> }

export type { TableOp }

export type GridData = {
  readonly tableId: number
  readonly viewId: number | null
  /** A field of the table by id (as the editor reads it), or undefined. */
  field(fieldId: number): DataField | undefined
  /** The table's fields in their order. */
  fields(): DataField[]
  /** Whether the engine still has every field of `fieldIds`: `field` hears that somebody deleted one a moment later. */
  holds(fieldIds: number[]): Promise<boolean>
  /** The records `ids` (in that order; ids that name no record are left out), with only `fieldNames` when given. */
  records(ids: number[], fieldNames?: string[]): Promise<GridRecord[]>
  /** One engine transaction: one undo step. */
  transact(ops: TableOp[]): Promise<void>
  /** One cell edit (`record.set`). */
  update(recordId: number, values: Record<string, DataRecordValue>, textBase?: Record<string, string>): Promise<void>
  /** Saves a column's width in the view (`tableView.setField`). */
  patchFieldWidth(fieldId: number, width: number): Promise<void>
  /** Saves how many columns the view freezes (`tableView.setConfig`). */
  setFrozen(count: number): Promise<void>
  /** A blob the document holds (`attachment.get`), or null. */
  blob(hash: string): Promise<{ bytes: Uint8Array; mimeType: string } | null>
  /** Sets `values` (field name → empty value) on the records `ids` in one transaction, the records found by the engine (`gridClear`). */
  clear(ids: number[], values: Record<string, DataRecordValue>): Promise<void>
  /** Stores a file as an attachment of the table; answers what an attachment cell holds for it. Without it, attachments cannot be added. */
  upload?(file: File): Promise<DataAttachment>
}

type Answer<T> = { result?: T; error?: unknown }

/** A field as the editor reads it: an AI field's configuration moved from the engine's `options.aiConfig` to `aiConfig` (as the editor's data source does). */
export function editorField(field: DataField): DataField {
  const options = (field.options ?? {}) as Record<string, unknown>
  if (!('aiConfig' in options)) return field
  const { aiConfig: config, ...rest } = options
  return { ...field, options: rest as DataField['options'], aiConfig: (config as AnyAIConfig | null | undefined) ?? null }
}

function toBase64(bytes: Uint8Array): string {
  let binary = ''
  for (let index = 0; index < bytes.length; index += 0x8000) binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000))
  return btoa(binary)
}

function fromBase64(text: string): Uint8Array {
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index)
  return bytes
}

/**
 * A `GridData` over the kit's engine for table `tableId` and view `viewId`; `reload()` reads the
 * fields again. Uploads store the file in the document (`attachment.add`) unless the host's
 * `upload` is given (as the editor's `uploadAttachment` is).
 */
export async function engineData(
  engine: KitEngine,
  tableId: number,
  viewId: number | null,
  options: { upload?: (file: File) => Promise<DataAttachment> } = {},
): Promise<GridData & { reload(): Promise<void> }> {
  const call = async <T>(method: string, params: unknown): Promise<T> => {
    const answer = JSON.parse(await engine.invoke<string>('call', method, JSON.stringify(params))) as Answer<T>
    if (answer.error) throw new Error(`${method}: ${JSON.stringify(answer.error)}`)
    return answer.result as T
  }
  let fields = new Map<number, DataField>()
  const reload = async () => {
    const document = await call<{ tables: Array<{ id: number; fields: DataField[] }> }>('file.get', {})
    const table = document.tables.find((item) => item.id === tableId)
    fields = new Map([...(table?.fields ?? [])].sort((a, b) => a.order - b.order).map((field) => [field.id, editorField(field)]))
  }
  await reload()
  return {
    tableId,
    viewId,
    reload,
    field: (fieldId) => fields.get(fieldId),
    fields: () => [...fields.values()],
    async holds(fieldIds) {
      const table = (await call<{ tables: Array<{ id: number; fields: DataField[] }> }>('file.get', {})).tables.find((item) => item.id === tableId)
      return fieldIds.every((id) => table?.fields.some((field) => field.id === id))
    },
    async records(ids, fieldNames) {
      if (!ids.length) return []
      return JSON.parse(await engine.invoke<string>('gridRecords', JSON.stringify({ tableId, ids, ...(fieldNames ? { fields: fieldNames } : {}) }))) as GridRecord[]
    },
    async transact(ops) {
      if (ops.length) await call('edit.transact', { ops })
    },
    async update(recordId, values, textBase) {
      await call('record.set', { tableId, recordId, values, ...(textBase && {textBase}) })
    },
    async patchFieldWidth(fieldId, width) {
      if (viewId != null) await call('tableView.setField', { tableId, viewId, fieldId, width })
    },
    async setFrozen(count) {
      if (viewId != null) await call('tableView.setConfig', { tableId, viewId, frozenColumnCount: count })
    },
    async blob(hash) {
      try {
        const blob = await call<{ data: string; mimeType: string }>('attachment.get', { hash })
        return { bytes: fromBase64(blob.data), mimeType: blob.mimeType }
      } catch {
        return null
      }
    },
    async clear(ids, values) {
      if (ids.length) await engine.invoke<string>('gridClear', JSON.stringify({ tableId, values }), Float64Array.from(ids))
    },
    upload:
      options.upload ??
      (async (file) => call<DataAttachment>('attachment.add', { tableId, name: file.name, mimeType: file.type, data: toBase64(new Uint8Array(await file.arrayBuffer())) })),
  }
}
