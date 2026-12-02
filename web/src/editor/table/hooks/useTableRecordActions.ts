import { type Dispatch, type SetStateAction } from 'react'
import { useTranslation } from 'react-i18next'
import { useTableDataSource, type TableOp } from '../ports/TableDataSource'
import { useTableHost } from '../ports/TableHost'
import type {
  DataDocument,
  DataField,
  DataRecord,
  DataRecordValue,
  DataTable,
} from '../../types/dataDocument'
import { normalizeAIConfig } from '../../types/aiConfig'
import {
  coerceValue,
  displayValue,
  emptyRecordValues,
  kanbanGroupToValue,
  reorderById,
  type RecordContextMenuState,
  type RowDropPosition,
} from '../lib/tableEditorShared'
import { aiCellStore, buildCellKey } from '../store/aiCellGenerationStore'
import {
  canRunAutoAIField,
  getAutoUpdateAIFieldPlan,
  getCreateTimeAIFieldPlan,
} from '../lib/aiFieldDependencies'
import {
  hasAIFieldPromptPlaceholders,
  materializeAIFieldPrompt,
} from '../lib/aiPromptInterpolation'

const NON_CLEARABLE_FIELD_TYPES = new Set<string>([
  'auto_number',
  'created_time',
  'last_modified_time',
  'created_by',
  'last_modified_by',
  'lookup',
  'rollup',
  'formula',
  'link_to_record',
  'user',
  'button',
])

async function mapWithConcurrency<Input, Output>(
  values: Input[],
  concurrency: number,
  mapper: (value: Input) => Promise<Output>,
) {
  const queue = [...values]
  const output: Output[] = []
  const workers = Array.from(
    { length: Math.max(1, Math.min(concurrency, values.length || 1)) },
    async () => {
      while (queue.length) {
        const value = queue.shift() as Input
        output.push(await mapper(value))
      }
    },
  )
  await Promise.all(workers)
  return output
}

function isClearableField(field: DataField) {
  if (field.readonly) return false
  return !NON_CLEARABLE_FIELD_TYPES.has(field.type)
}

type UseTableRecordActionsArgs = {
  document: DataDocument | null
  activeTable: DataTable | null
  fields: DataField[]
  records: DataRecord[]
  groupField: DataField | null
  canReorderRows: boolean
  canMoveKanbanCards: boolean
  selectedRecordIds: Set<number>
  setBusy: Dispatch<SetStateAction<boolean>>
  setError: Dispatch<SetStateAction<string>>
  setRecords: Dispatch<SetStateAction<DataRecord[]>>
  setSelectedRecord: Dispatch<SetStateAction<DataRecord | null>>
  setSelectedRecordIds: Dispatch<SetStateAction<Set<number>>>
  setRecordContextMenu: Dispatch<SetStateAction<RecordContextMenuState>>
  loadRecords: () => Promise<void>
  setStatus: (message: string) => void
  copyTextToClipboard: (text: string, successMessage: string) => Promise<void>
  /** Refreshes the undo/redo toolbar state after a server write; optional so existing callers and tests keep working untouched. */
  refreshHistoryState?: () => void
}

export function useTableRecordActions({
  document,
  activeTable,
  fields,
  records,
  groupField,
  canReorderRows,
  canMoveKanbanCards,
  selectedRecordIds,
  setBusy,
  setError,
  setRecords,
  setSelectedRecord,
  setSelectedRecordIds,
  setRecordContextMenu,
  loadRecords,
  setStatus,
  copyTextToClipboard,
  refreshHistoryState,
}: UseTableRecordActionsArgs) {
  const { t } = useTranslation('table')
  const dataSource = useTableDataSource()
  const { ai } = useTableHost()
  async function createRecordFromValues(
    values: Record<string, DataRecordValue>,
  ) {
    if (!document || !activeTable) return null
    const record = await dataSource.records.create({
      documentId: document.id,
      tableId: activeTable.id,
      values: {
        ...emptyRecordValues(fields),
        ...values,
      },
    })
    setRecords((items) => [...items, record])
    window.dispatchEvent(new CustomEvent('kition:data-document:record:upsert', {
      detail: { vaultPath: document.path, tableId: activeTable.id, recordIds: [record.id] },
    }))
    // Fill auto-update AI columns for the new row in the background so the
    // row shows immediately and cells populate as each extraction lands
    // (matching the auto-fill behavior on cell edits).
    void runCreateTimeAIFields(record)
    return record
  }

  // runCreateTimeAIFields fires the enabled + auto_update AI columns whose
  // source data is already present on a freshly created record. Blank rows
  // (addRecord with no values) leave every source empty, so nothing fires.
  async function runCreateTimeAIFields(record: DataRecord) {
    if (!document || !activeTable) return
    const plan = getCreateTimeAIFieldPlan(fields)
    if (plan.cyclicFieldIds.length) {
      setError('AI field dependency cycle detected')
      return
    }
    let currentRecord = record
    for (const field of plan.fields) {
      if (!canRunAutoAIField(currentRecord, field, fields)) continue
      const updatedRecord = await executeAIField(currentRecord, field)
      if (updatedRecord) currentRecord = updatedRecord
    }
  }

  async function addRecord(
    initialValues: Record<string, DataRecordValue> = {},
  ) {
    if (!document || !activeTable) return
    setBusy(true)
    try {
      await createRecordFromValues(initialValues)
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.createRecordFailed'),
      )
    } finally {
      setBusy(false)
    }
  }

  async function createRecordsNear(
    anchorRecord: DataRecord,
    count: number,
    position: RowDropPosition,
    valuesForRecord: () => Record<string, DataRecordValue>,
    successMessage: string,
  ) {
    if (!document || !activeTable) return
    const safeCount = Math.max(1, Math.min(50, Math.floor(count) || 1))
    const at = canReorderRows && anchorRecord.row_key
      ? (position === 'after' ? { after: anchorRecord.row_key } : { before: anchorRecord.row_key })
      : null
    setBusy(true)
    try {
      await dataSource.transact({ documentId: document.id, ops: [{
        op: 'records.create',
        tableId: activeTable.id,
        at,
        records: Array.from({ length: safeCount }, () => valuesForRecord()),
      }] })
      // The transaction only returns the new row keys, not full records, so
      // refetch to pick up the created rows (and their server-assigned ids).
      await loadRecords()
      setStatus(successMessage)
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.createRecordFailed'),
      )
      void loadRecords()
    } finally {
      setBusy(false)
    }
  }

  async function insertRecordsNear(
    anchorRecord: DataRecord,
    count: number,
    position: RowDropPosition,
  ) {
    await createRecordsNear(
      anchorRecord,
      count,
      position,
      () => emptyRecordValues(fields),
      count > 1 ? t('editor.recordsInserted', { count }) : t('editor.recordInserted'),
    )
  }

  async function duplicateRecord(anchorRecord: DataRecord) {
    await createRecordsNear(
      anchorRecord,
      1,
      'after',
      () => ({ ...(anchorRecord.values || {}) }),
      t('editor.recordDuplicated'),
    )
  }

  async function runAutoUpdateAIFields(
    record: DataRecord,
    changedField: DataField,
  ) {
    if (!document || !activeTable) return record
    const plan = getAutoUpdateAIFieldPlan(fields, [changedField.id])
    if (plan.cyclicFieldIds.length) {
      setError('AI field dependency cycle detected')
      return record
    }
    let currentRecord = record
    for (const field of plan.fields) {
      if (!canRunAutoAIField(currentRecord, field, fields)) continue
      const updatedRecord = await executeAIField(currentRecord, field)
      if (updatedRecord) currentRecord = updatedRecord
    }
    return currentRecord
  }

  async function updateCell(
    record: DataRecord,
    field: DataField,
    raw: DataRecordValue,
    originalText?: string,
  ) {
    if (!document || !activeTable || field.readonly) return false
    const nextValue = coerceValue(field, raw)
    try {
      const updatedRecord = await dataSource.records.update({
        documentId: document.id,
        tableId: activeTable.id,
        recordId: record.id,
        values: { [field.name]: nextValue },
        ...(originalText !== undefined && {textBase: { [field.name]: originalText }}),
      })
      setRecords(items => items.map(item => item.id === record.id ? updatedRecord : item))
      setSelectedRecord(current => current?.id === record.id ? updatedRecord : current)
      window.dispatchEvent(new CustomEvent('kition:data-document:record:upsert', {
        detail: { vaultPath: document.path, tableId: activeTable.id, recordIds: [record.id] },
      }))
      refreshHistoryState?.()
      await runAutoUpdateAIFields(updatedRecord, field)
      return true
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.saveFailed'),
      )
      void loadRecords()
      return false
    }
  }

  async function runAIField(record: DataRecord, field: DataField) {
    const updatedRecord = await executeAIField(record, field)
    if (!updatedRecord) return null
    return runAutoUpdateAIFields(updatedRecord, field)
  }

  async function executeAIField(record: DataRecord, field: DataField) {
    if (!document || !activeTable || !ai) return
    const config = normalizeAIConfig(field.ai_config)
    if (!config?.enabled) return
    const controller = new AbortController()
    const cellKey = buildCellKey(activeTable.id, record.id, field.id)
    aiCellStore.cancel(cellKey)
    aiCellStore.start(cellKey, config.type, controller)
    try {
      const runtimeModel = await ai.resolveRuntimeModel(config)
      const executionConfig = materializeAIFieldPrompt(config, record, fields)
      const result = await ai.runCell(
        {
          documentId: document.id,
          tableId: activeTable.id,
          recordId: record.id,
          fieldId: field.id,
          action: executionConfig.type,
          config: executionConfig,
          force: true,
          runtime_model: runtimeModel,
        },
        { signal: controller.signal },
      )
      setRecords((items) =>
        items.map((item) => (item.id === record.id ? result.record : item)),
      )
      setSelectedRecord((current) =>
        current?.id === record.id ? result.record : current,
      )
      aiCellStore.complete(cellKey)
      setStatus(`${field.title} generated`)
      return result.record
    } catch (requestError) {
      if (requestError instanceof DOMException && requestError.name === 'AbortError') {
        aiCellStore.complete(cellKey)
        return
      }
      const message = requestError instanceof Error ? requestError.message : t('editor.aiGenerationFailed')
      aiCellStore.fail(cellKey, message)
      setError(`${field.title}: ${message}`)
      return null
    }
  }

  async function runAIFieldBatchForRecords(
    field: DataField,
    recordIds: number[],
    scope: string,
  ) {
    if (!document || !activeTable || !ai) return
    const config = normalizeAIConfig(field.ai_config)
    if (!config?.enabled) return
    const ids = Array.from(
      new Set(recordIds.filter((recordId) => Number.isFinite(recordId) && recordId > 0)),
    ).slice(0, 100)
    if (!ids.length) {
      setError(t('feedback.selectRecordsToGenerate'))
      return
    }
    setBusy(true)
    const controller = new AbortController()
    for (const id of ids) {
      const key = buildCellKey(activeTable.id, id, field.id)
      aiCellStore.cancel(key)
      aiCellStore.start(key, config.type, controller)
    }
    setStatus(`${field.title}: generating ${ids.length} record${ids.length === 1 ? '' : 's'}…`)
    try {
      const runtimeModel = await ai.resolveRuntimeModel(config)
      if (hasAIFieldPromptPlaceholders(config)) {
        const read = new Map((await recordsOf(ids)).map((record) => [record.id, record]))
        const generated = await mapWithConcurrency(ids, 3, async (recordId) => {
          const record = read.get(recordId) as DataRecord | undefined
          if (!record) return { recordId, error: t('editor.recordNotLoaded') } as const
          try {
            const executionConfig = materializeAIFieldPrompt(config, record, fields)
            const result = await ai.runCell(
              {
                documentId: document.id,
                tableId: activeTable.id,
                recordId: record.id,
                fieldId: field.id,
                action: executionConfig.type,
                config: executionConfig,
                force: true,
                runtime_model: runtimeModel,
              },
              { signal: controller.signal },
            )
            return { recordId, record: result.record } as const
          } catch (requestError) {
            return {
              recordId,
              error: requestError instanceof Error
                ? requestError.message
                : t('editor.aiGenerationFailed'),
            } as const
          }
        })
        const successful = generated.flatMap((item) => ('record' in item ? [item.record] : []))
        const failures = generated.flatMap((item) => ('error' in item ? [item] : []))
        if (successful.length) {
          const updatedById = new Map(successful.map((record) => [record.id, record]))
          setRecords((items) => items.map((item) => updatedById.get(item.id) || item))
          setSelectedRecord((current) => (current ? updatedById.get(current.id) || current : current))
          for (const record of successful) {
            await runAutoUpdateAIFields(record, field)
          }
        }
        for (const id of ids) {
          const key = buildCellKey(activeTable.id, id, field.id)
          const failure = failures.find((item) => item.recordId === id)
          if (failure) aiCellStore.fail(key, failure.error)
          else aiCellStore.complete(key)
        }
        if (failures.length) {
          setError(
            `${field.title}: ${successful.length} generated, ${failures.length} failed. ${failures[0].error}`,
          )
        } else {
          setStatus(`${field.title}: ${successful.length} generated`)
        }
        return
      }
      const result = await ai.runBatch(
        {
          documentId: document.id,
          tableId: activeTable.id,
          fieldId: field.id,
          action: config.type,
          config,
          record_ids: ids,
          scope,
          force: true,
          limit: 100,
          runtime_model: runtimeModel,
        },
        { signal: controller.signal },
      )
      if (result.items.length) {
        const updatedById = new Map(result.items.map((item) => [item.record.id, item.record]))
        setRecords((items) => items.map((item) => updatedById.get(item.id) || item))
        setSelectedRecord((current) => (current ? updatedById.get(current.id) || current : current))
        for (const item of result.items) {
          await runAutoUpdateAIFields(item.record, field)
        }
      }
      for (const id of ids) {
        const key = buildCellKey(activeTable.id, id, field.id)
        const failure = result.errors?.find((entry) => entry.record_id === id)
        if (failure) aiCellStore.fail(key, failure.message)
        else aiCellStore.complete(key)
      }
      if (result.failed) {
        const firstError = result.errors?.[0]?.message || t('editor.someRecordsFailed')
        setError(t('editor.aiBatchPartly', { field: field.title, completed: result.completed, failed: result.failed, error: firstError }))
      } else {
        setStatus(t('editor.aiBatchDone', { field: field.title, completed: result.completed }))
      }
    } catch (requestError) {
      const message = requestError instanceof Error ? requestError.message : t('editor.aiBatchFailed')
      for (const id of ids) {
        const key = buildCellKey(activeTable.id, id, field.id)
        aiCellStore.fail(key, message)
      }
      setError(message)
    } finally {
      setBusy(false)
    }
  }

  async function removeRecord(recordId: number) {
    if (!document || !activeTable) return
    setBusy(true)
    try {
      await dataSource.records.delete({ documentId: document.id, tableId: activeTable.id, recordId })
      setRecords((items) => items.filter((item) => item.id !== recordId))
      setSelectedRecord(current => current?.id === recordId ? null : current)
      setSelectedRecordIds((current) => {
        const next = new Set(current)
        next.delete(recordId)
        return next
      })
      setRecordContextMenu((current) =>
        current?.recordId === recordId ? null : current,
      )
      window.dispatchEvent(new CustomEvent('kition:data-document:record:delete', {
        detail: { vaultPath: document.path, tableId: activeTable.id, recordIds: [recordId] },
      }))
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.deleteFailed'),
      )
    } finally {
      setBusy(false)
    }
  }

  /**
   * The records `ids` of the active table, as the editor holds them or read now (the grid holds
   * only the records it read: it draws the rest from the engine), in the order asked.
   */
  async function recordsOf(ids: number[]): Promise<Array<Pick<DataRecord, 'id' | 'row_key' | 'values'>>> {
    if (!activeTable) return []
    const held = new Map<number, Pick<DataRecord, 'id' | 'row_key' | 'values'>>(records.map((record) => [record.id, record]))
    const missing = ids.filter((id) => !held.has(id))
    if (missing.length) for (const record of await dataSource.grid.records({ tableId: activeTable.id, ids: missing })) held.set(record.id, record)
    return ids.flatMap((id) => held.get(id) ?? [])
  }

  async function selectedRowKeys(): Promise<string[]> {
    return (await recordsOf(Array.from(selectedRecordIds))).map((record) => record.row_key).filter(Boolean)
  }

  async function removeSelectedRecords() {
    if (!document || !activeTable) return
    if (!selectedRecordIds.size) return
    const rowKeys = await selectedRowKeys()
    if (!rowKeys.length) return
    const idsSnapshot = new Set(selectedRecordIds)
    setBusy(true)
    try {
      if (rowKeys.length > 1) {
        await dataSource.records.bulkDelete({
          documentId: document.id,
          tableId: activeTable.id,
          row_keys: rowKeys,
        })
      } else {
        await Promise.all(
          Array.from(idsSnapshot).map((recordId) =>
            dataSource.records.delete({ documentId: document.id, tableId: activeTable.id, recordId }),
          ),
        )
      }
      setRecords((items) => items.filter((item) => !idsSnapshot.has(item.id)))
      setSelectedRecordIds(new Set())
      window.dispatchEvent(new CustomEvent('kition:data-document:record:delete', {
        detail: { vaultPath: document.path, tableId: activeTable.id, recordIds: Array.from(idsSnapshot) },
      }))
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.bulkDeleteFailed'),
      )
    } finally {
      setBusy(false)
    }
  }

  async function duplicateSelectedRecords() {
    if (!document || !activeTable) return
    if (!selectedRecordIds.size) return
    const rowKeys = await selectedRowKeys()
    if (!rowKeys.length) return
    setBusy(true)
    try {
      await dataSource.records.bulkCopy({
        documentId: document.id,
        tableId: activeTable.id,
        row_keys: rowKeys,
      })
      await loadRecords()
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error ? requestError.message : t('editor.bulkCopyFailed'),
      )
    } finally {
      setBusy(false)
    }
  }

  async function moveKanbanRecord(
    recordId: number,
    group: string,
    targetRecordId?: number,
  ) {
    if (!document || !activeTable || !groupField || !canMoveKanbanCards) return
    const record = records.find((item) => item.id === recordId)
    if (!record?.row_key) return
    const nextGroupValue = kanbanGroupToValue(groupField, group)
    const nextGroupDisplay = displayValue(nextGroupValue) || 'Empty'
    let nextRecords = records.map((item) =>
      item.id === recordId
        ? {
            ...item,
            values: { ...item.values, [groupField.name]: nextGroupValue },
          }
        : item,
    )

    if (targetRecordId && targetRecordId !== recordId) {
      nextRecords = reorderById(nextRecords, recordId, targetRecordId)
    } else {
      const movedRecord = nextRecords.find((item) => item.id === recordId)
      if (movedRecord) {
        const remainingRecords = nextRecords.filter(
          (item) => item.id !== recordId,
        )
        const insertIndex = remainingRecords.reduce(
          (lastIndex, item, index) => {
            const itemGroup =
              displayValue(item.values?.[groupField.name] ?? null) || 'Empty'
            return itemGroup === nextGroupDisplay ? index + 1 : lastIndex
          },
          remainingRecords.length,
        )
        nextRecords = [
          ...remainingRecords.slice(0, insertIndex),
          movedRecord,
          ...remainingRecords.slice(insertIndex),
        ]
      }
    }

    const movedIndex = nextRecords.findIndex((item) => item.id === recordId)
    const beforeRowKey = nextRecords[movedIndex + 1]?.row_key ?? null
    try {
      await dataSource.transact({ documentId: document.id, ops: [
        {
          op: 'cells.set',
          tableId: activeTable.id,
          records: [{ rowKey: record.row_key, values: { [groupField.name]: nextGroupValue } }],
        },
        {
          op: 'records.move',
          tableId: activeTable.id,
          rowKeys: [record.row_key],
          before: beforeRowKey,
        },
      ] })
      setRecords(nextRecords)
      refreshHistoryState?.()
    } catch (requestError) {
      setError(
        requestError instanceof Error
          ? requestError.message
          : t('editor.cardMoveFailed'),
      )
      void loadRecords()
    }
  }

  async function copyRecordURL(record: DataRecord) {
    const base = window.location.href.split('#')[0]
    await copyTextToClipboard(
      `${base}#record-${record.id}`,
      t('editor.recordUrlCopied'),
    )
  }

  return {
    addRecord,
    copyRecordURL,
    duplicateRecord,
    duplicateSelectedRecords,
    insertRecordsNear,
    moveKanbanRecord,
    removeRecord,
    removeSelectedRecords,
    runAIField,
    runAIFieldBatchForRecords,
    updateCell,
  }
}
