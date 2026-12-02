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
import { Button, TextInput } from '@kition/sdk/editor'
import { OverflowStrip } from '@kition/tessera/ui'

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
  // The right part of the editor's one row (TableEditorToolbar): the view's tools, then the search.
  // In a narrow row the tools show as icons (editor.css); narrower still, they scroll sideways in a
  // Tessera OverflowStrip (its edge buttons scroll them) while the search stays in view beside it.
  // Their panels draw at the end of the page, so the strip does not clip them.
  return (
    <>
      {!readOnly && <OverflowStrip
        className="data-inline-property-bar"
        panelClassName="data-inline-property-tools"
        labels={{ start: t('propertyBar.scrollToolsStart'), end: t('propertyBar.scrollToolsEnd') }}
        testId="ktable-toolbar-scroll"
        resetKey={`${viewMode}:${selectedRecordCount > 0}`}
      >
        <Button
          size="sm"
          variant="primary"
          className="data-inline-add-record-button"
          onClick={onAddRecord}
          disabled={busy}
        >
          <Plus className="size-4" />
          {t('propertyBar.addRecord')}
        </Button>
        <span className="data-inline-toolbar-divider" aria-hidden="true" />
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
            <span className="data-inline-property-divider" />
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
