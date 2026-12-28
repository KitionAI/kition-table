import { CopyIcon as Copy, PlusIcon as Plus, SearchIcon as Search, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import { useTranslation } from 'react-i18next'
import type { DataField } from '../../types/dataDocument'
import {
  type DataInlineFilterGroup,
  type DataInlineGroupItem,
  type DataInlineSortItem,
  type DataInlineViewMode,
  type GridRowHeightKey,
  type ToolbarPanel,
} from '../lib/tableEditorShared'

import { FilterPopover } from '../filter'
import {
  TableEditorCoverControl,
  TableEditorFieldConfigControl,
  TableEditorFreezeControl,
  TableEditorMultiGroupControl,
  TableEditorMultiSortControl,
  TableEditorRowHeightControl,
} from './TableEditorToolbarControls'
import { Button, TextInput } from '@kition/base/editor'
import { OverflowStrip } from '@kition/tessera/ui'
import { useLayoutEffect, useRef, useState } from 'react'

/**
 * How much of the toolbar's labels give way so its tools fit the row (0: all labels; 1: the
 * settings as icons; 2: New record as an icon too; 3: the search as its icon, wide again while in use), measured, not guessed from the window: a step
 * is taken while the tools overflow, and taken back once the row is wider than when it was taken.
 * Only past the last step do the tools scroll.
 */
/** The last step: the settings and New record as icons, and the search as its icon alone. */
const MAX_FIT = 3

function useToolbarFit(resetKey: string) {
  const panel = useRef<HTMLDivElement | null>(null)
  const [level, setLevel] = useState(0)
  // The row's width when each step was taken.
  const takenAt = useRef<number[]>([])
  const rowOf = (element: HTMLElement | null) => (element?.closest('.data-inline-topbar') as HTMLElement | null) ?? element?.parentElement ?? null
  const overflows = (element: HTMLElement) => element.scrollWidth - element.clientWidth > 1
  // After each render: one more step while the tools overflow.
  useLayoutEffect(() => {
    const element = panel.current
    const row = rowOf(element)
    if (row) row.dataset.compact = String(level)
    if (!element || !row) return
    if (level < MAX_FIT && overflows(element)) {
      takenAt.current[level] = row.clientWidth
      setLevel(level + 1)
    }
  })
  useLayoutEffect(() => {
    takenAt.current = []
    setLevel(0)
  }, [resetKey])
  // The row or the tools change size (the window, the panel beside, fonts arriving): take back
  // every step taken while the row was narrower than it is now (the effect above takes again the
  // ones still needed), or take one more while they overflow.
  useLayoutEffect(() => {
    const element = panel.current
    const row = rowOf(element)
    if (!element || !row || typeof ResizeObserver === 'undefined') return undefined
    const observer = new ResizeObserver(() => {
      setLevel((current) => {
        let back = current
        while (back > 0 && takenAt.current[back - 1] !== undefined && row.clientWidth > takenAt.current[back - 1] + 1) back -= 1
        if (back < current) return back
        if (current < MAX_FIT && overflows(element)) {
          takenAt.current[current] = row.clientWidth
          return current + 1
        }
        return current
      })
    })
    observer.observe(row)
    observer.observe(element)
    return () => observer.disconnect()
  }, [])
  return { panel, level }
}

export function TableEditorToolbarPropertyBar({
  readOnly = false,
  busy,
  fields,
  hiddenFieldNames,
  onResetHiddenFields,
  onToggleFieldVisibility,
  onEditField,
  onDuplicateField,
  onDeleteField,
  onAddDefaultField,
  filterTree,
  onFilterTreeChange,
  sortItems,
  onSortItemsChange,
  groupableFields,
  groupItems,
  onGroupItemsChange,
  viewMode,
  coverFieldName,
  coverField,
  coverFields,
  onCoverFieldNameChange,
  onResetCoverField,
  rowHeightKey,
  onRowHeightKeyChange,
  frozenColumnCount,
  onFrozenColumnCountChange,
  toolbarPanel,
  onToolbarPanelChange,
  selectedRecordCount,
  onRemoveSelectedRecords,
  onDuplicateSelectedRecords,
  agentOpen,
  onToggleAgent,
  agentDisabled,
  query,
  onQueryChange,
  onAddRecord,
}: {
  readOnly?: boolean
  busy: boolean
  fields: DataField[]
  hiddenFieldNames: Set<string>
  onResetHiddenFields: () => void
  onToggleFieldVisibility: (fieldName: string, checked: boolean) => void
  onEditField: (field: DataField) => void
  onDuplicateField: (field: DataField) => void
  onDeleteField: (field: DataField) => void
  onAddDefaultField: () => void
  filterTree: DataInlineFilterGroup | null
  onFilterTreeChange: (next: DataInlineFilterGroup | null) => void
  sortItems: DataInlineSortItem[]
  onSortItemsChange: (items: DataInlineSortItem[]) => void
  groupableFields: DataField[]
  groupItems: DataInlineGroupItem[]
  onGroupItemsChange: (items: DataInlineGroupItem[]) => void
  viewMode: DataInlineViewMode
  coverFieldName: string
  coverField: DataField | null
  coverFields: DataField[]
  onCoverFieldNameChange: (value: string) => void
  onResetCoverField: () => void
  rowHeightKey: GridRowHeightKey
  onRowHeightKeyChange: (value: GridRowHeightKey) => void
  frozenColumnCount: number
  onFrozenColumnCountChange: (count: number) => void
  toolbarPanel: ToolbarPanel
  onToolbarPanelChange: (panel: ToolbarPanel) => void
  selectedRecordCount: number
  onRemoveSelectedRecords: () => void
  onDuplicateSelectedRecords: () => void
  agentOpen: boolean
  onToggleAgent: () => void
  agentDisabled: boolean
  query: string
  onQueryChange: (value: string) => void
  onAddRecord: () => void
}) {
  const { t } = useTranslation('table')
  const fit = useToolbarFit(`${viewMode}:${selectedRecordCount > 0}`)
  // The rest of the editor's one row (TableEditorToolbar), after the views: New record (the one
  // filled button), the view's settings, the selection's actions, then the search at the far right.
  // When the row has no room the tools show as icons (useToolbarFit, editor.css); past that they scroll sideways in a
  // Tessera OverflowStrip (its edge buttons scroll them) while the search stays in view beside it.
  // Their panels draw at the end of the page, so the strip does not clip them.
  return (
    <>
      {!readOnly && <span className="data-inline-toolbar-sep" aria-hidden="true" />}
      {!readOnly && <OverflowStrip
        className="data-inline-property-bar"
        panelClassName="data-inline-property-tools"
        labels={{ start: t('propertyBar.scrollToolsStart'), end: t('propertyBar.scrollToolsEnd') }}
        testId="ktable-toolbar-scroll"
        resetKey={`${viewMode}:${selectedRecordCount > 0}`}
        panelRef={fit.panel}
      >
        <Button
          size="sm"
          variant="primary"
          className="data-inline-add-record-button"
          onClick={onAddRecord}
          disabled={busy}
          aria-label={t('propertyBar.newRecord')}
          title={t('propertyBar.newRecord')}
          data-testid="ktable-toolbar-add-record"
        >
          <Plus className="size-4" />
          <span className="data-inline-add-record-label">{t('propertyBar.newRecord')}</span>
        </Button>
        <span className="data-inline-toolbar-gap" aria-hidden="true" />
        <TableEditorFieldConfigControl
          fields={fields}
          hiddenFieldNames={hiddenFieldNames}
          open={toolbarPanel === 'hidden'}
          onOpenChange={(open) => onToolbarPanelChange(open ? 'hidden' : null)}
          onResetHiddenFields={onResetHiddenFields}
          onToggleFieldVisibility={onToggleFieldVisibility}
          busy={busy}
          onEditField={onEditField}
          onDuplicateField={onDuplicateField}
          onDeleteField={onDeleteField}
          onOpenAddField={onAddDefaultField}
        />
        <FilterPopover
          open={toolbarPanel === 'filter'}
          onOpenChange={(o) => onToolbarPanelChange(o ? 'filter' : null)}
          fields={fields}
          value={filterTree}
          onChange={onFilterTreeChange}
        />
        <TableEditorMultiSortControl
          fields={fields}
          sortItems={sortItems}
          open={toolbarPanel === 'sort'}
          onOpenChange={(open) => onToolbarPanelChange(open ? 'sort' : null)}
          onSortItemsChange={onSortItemsChange}
        />
        <TableEditorMultiGroupControl
          groupableFields={groupableFields}
          groupItems={groupItems}
          open={toolbarPanel === 'group'}
          onOpenChange={(open) => onToolbarPanelChange(open ? 'group' : null)}
          onGroupItemsChange={onGroupItemsChange}
        />

        {viewMode === 'gallery' ? (
          <TableEditorCoverControl
            coverField={coverField}
            coverFieldName={coverFieldName}
            coverFields={coverFields}
            open={toolbarPanel === 'cover'}
            onOpenChange={(open) => onToolbarPanelChange(open ? 'cover' : null)}
            onCoverFieldNameChange={onCoverFieldNameChange}
            onResetCoverField={onResetCoverField}
          />
        ) : null}

        {viewMode === 'grid' ? (
          <>
            <TableEditorRowHeightControl
              rowHeightKey={rowHeightKey}
              open={toolbarPanel === 'rowHeight'}
              onOpenChange={(open) =>
                onToolbarPanelChange(open ? 'rowHeight' : null)
              }
              onRowHeightKeyChange={onRowHeightKeyChange}
            />
            <TableEditorFreezeControl
              fields={fields}
              frozenColumnCount={frozenColumnCount}
              open={toolbarPanel === 'freeze'}
              onOpenChange={(open) =>
                onToolbarPanelChange(open ? 'freeze' : null)
              }
              onFrozenColumnCountChange={onFrozenColumnCountChange}
            />
          </>
        ) : null}

        {selectedRecordCount ? (
          <>
            <span className="data-inline-toolbar-sep" aria-hidden="true" />
            <Button
              size="sm"
              variant="secondary"
              className="data-inline-add-record-button"
              onClick={onDuplicateSelectedRecords}
              disabled={busy}
            >
              <Copy className="size-4" />
              {t('propertyBar.duplicateCount', { count: selectedRecordCount })}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="data-inline-danger-button"
              onClick={onRemoveSelectedRecords}
              disabled={busy}
            >
              <Trash2 className="size-4" />
              {t('propertyBar.deleteCount', { count: selectedRecordCount })}
            </Button>
          </>
        ) : null}
      </OverflowStrip>}
      <span className="data-inline-toolbar-spacer" />
      <TextInput
        size="xs"
        wrapperClassName="data-inline-search"
        prefix={<Search size={16} />}
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        placeholder={t('propertyBar.searchRecords')}
        aria-label={t('propertyBar.searchRecords')}
        data-testid="ktable-toolbar-search"
      />
    </>
  )
}
