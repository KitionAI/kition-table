import type { Dispatch, SetStateAction } from 'react'
import type { DataAttachment, DataDocument, DataField, DataRecord, DataTable, DataView } from '../../types/dataDocument'
import {
  type ImagePreviewState,
  type RecordContextMenuState,
} from '../lib/tableEditorShared'
import { useTableNotify } from '../ports/TableHost'
import { useTableRecordActions } from './useTableRecordActions'
import { useTableStructureActions } from './useTableStructureActions'

type UseTableEditorActionsArgs = {
  documentPath: string
  document: DataDocument | null
  activeTable: DataTable | null
  tableViews: DataView[]
  fields: DataField[]
  records: DataRecord[]
  /** Every record of the active table, read when an action needs them all. */
  allRecords: () => Promise<DataRecord[]>
  groupField: DataField | null
  canReorderRows: boolean
  canMoveKanbanCards: boolean
  selectedRecordIds: Set<number>
  chooseImportFile: () => void
  setBusy: Dispatch<SetStateAction<boolean>>
  setError: Dispatch<SetStateAction<string>>
  setDocument: Dispatch<SetStateAction<DataDocument | null>>
  setRecords: Dispatch<SetStateAction<DataRecord[]>>
  setSelectedRecord: Dispatch<SetStateAction<DataRecord | null>>
  setSelectedRecordIds: Dispatch<SetStateAction<Set<number>>>
  setRecordContextMenu: Dispatch<SetStateAction<RecordContextMenuState>>
  setEditingField: Dispatch<SetStateAction<DataField | null>>
  setViewCreateOpen: Dispatch<SetStateAction<boolean>>
  setActiveViewId: Dispatch<SetStateAction<number | null>>
  setImagePreview: Dispatch<SetStateAction<ImagePreviewState>>
  refreshDocument: (preferredTableId?: number | null, preferredViewId?: number | null) => Promise<void>
  loadRecords: () => Promise<void>
  /** Refreshes the undo/redo toolbar state after a server write; optional so existing callers and tests keep working untouched. */
  refreshHistoryState?: () => void
}

export function useTableEditorActions({
  documentPath,
  document,
  activeTable,
  tableViews,
  fields,
  records,
  allRecords,
  groupField,
  canReorderRows,
  canMoveKanbanCards,
  selectedRecordIds,
  chooseImportFile,
  setBusy,
  setError,
  setDocument,
  setRecords,
  setSelectedRecord,
  setSelectedRecordIds,
  setRecordContextMenu,
  setEditingField,
  setViewCreateOpen,
  setActiveViewId,
  setImagePreview,
  refreshDocument,
  loadRecords,
  refreshHistoryState,
}: UseTableEditorActionsArgs) {
  const notify = useTableNotify()
  function setStatus(message: string) {
    notify.success(message)
  }

  function openAttachmentPreview(items: DataAttachment[], index: number) {
    if (!items.length) return
    const safeIndex = Math.min(Math.max(index, 0), items.length - 1)
    setImagePreview({ items, index: safeIndex })
  }

  async function copyTextToClipboard(text: string, successMessage: string) {
    try {
      await navigator.clipboard.writeText(text)
      setStatus(successMessage)
    } catch {
      setStatus(text)
    }
  }

  const structureActions = useTableStructureActions({
    documentPath,
    document,
    activeTable,
    tableViews,
    fields,
    allRecords,
    chooseImportFile,
    setBusy,
    setError,
    setDocument,
    setRecords,
    setEditingField,
    setViewCreateOpen,
    setActiveViewId,
    refreshDocument,
    loadRecords,
    setStatus,
    copyTextToClipboard,
    refreshHistoryState,
  })

  const recordActions = useTableRecordActions({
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
  })

  return {
    ...structureActions,
    ...recordActions,
    copyTextToClipboard,
    openAttachmentPreview,
  }
}
