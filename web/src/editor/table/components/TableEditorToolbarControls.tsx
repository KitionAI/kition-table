import { ArrowUpDownIcon as ArrowUpDown, CopyIcon as Copy, EyeIcon as Eye, EyeOffIcon as EyeOff, GalleryHorizontalEndIcon as GalleryHorizontalEnd, GripVerticalIcon as GripVertical, GroupIcon as Group, LockIcon as Lock, EllipsisIcon as MoreHorizontal, PencilIcon as Pencil, PinIcon as Pin, PlusIcon as Plus, Rows3Icon as Rows3, SearchIcon as Search, Settings2Icon as Settings2, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import type { DataField } from '../../types/dataDocument'
import {
  fieldIconComponent,
  getFieldIcon,
  getSortDirectionLabelKeys,
  type DataInlineGroupItem,
  type DataInlineSortItem,
  type GridRowHeightKey,
  type SortDirection,
} from '../lib/tableEditorShared'
import { cn } from '../../../lib/cn'

import { ToolbarPopover } from './TableEditorOverlays'
import { Button, IconButton, MenuButton, MenuItem, Select, TextInput } from '@kition/base/editor'
import { MenuSelect, RadioGroup } from '@kition/tessera/ui'

function FieldConfigRowMenu({
  field,
  isPrimary,
  busy,
  visible,
  onEdit,
  onDuplicate,
  onToggleVisibility,
  onDelete,
}: {
  field: DataField
  isPrimary: boolean
  busy: boolean
  visible: boolean
  onEdit: (field: DataField) => void
  onDuplicate: (field: DataField) => void
  onToggleVisibility: (field: DataField, nextVisible: boolean) => void
  onDelete: (field: DataField) => void
}) {
  const { t } = useTranslation('table')
  return (
    <MenuButton
      portal
      align="end"
      trigger={({ open, toggle }) => (
        <IconButton
          icon={MoreHorizontal}
          label={t('toolbar.moreActions')}
          size="2xs"
          aria-haspopup="menu"
          aria-expanded={open}
          onClick={(event) => {
            event.stopPropagation()
            toggle()
          }}
        />
      )}
    >
      <MenuItem icon={Pencil} label={t('toolbar.editField')} disabled={busy} onSelect={() => onEdit(field)} />
      <MenuItem icon={Copy} label={t('toolbar.duplicateField')} disabled={busy} onSelect={() => onDuplicate(field)} />
      {!isPrimary ? (
        <MenuItem
          icon={visible ? EyeOff : Eye}
          label={visible ? t('toolbar.hideField') : t('toolbar.showField')}
          disabled={busy}
          onSelect={() => onToggleVisibility(field, !visible)}
        />
      ) : null}
      {!isPrimary ? (
        <MenuItem icon={Trash2} label={t('toolbar.deleteField')} tone="danger" disabled={busy} onSelect={() => onDelete(field)} />
      ) : null}
    </MenuButton>
  )
}

export function TableEditorFieldConfigControl({
  fields,
  hiddenFieldNames,
  open,
  onOpenChange,
  onResetHiddenFields,
  onToggleFieldVisibility,
  busy,
  onEditField,
  onDuplicateField,
  onDeleteField,
  onOpenAddField,
}: {
  fields: DataField[]
  hiddenFieldNames: Set<string>
  open: boolean
  onOpenChange: (open: boolean) => void
  onResetHiddenFields: () => void
  onToggleFieldVisibility: (fieldName: string, checked: boolean) => void
  busy: boolean
  onEditField: (field: DataField) => void
  onDuplicateField: (field: DataField) => void
  onDeleteField: (field: DataField) => void
  onOpenAddField: () => void
}) {
  const [query, setQuery] = useState('')
  const { t } = useTranslation('table')

  useEffect(() => {
    if (!open) setQuery('')
  }, [open])

  const filteredFields = useMemo(() => {
    const needle = query.trim().toLowerCase()
    if (!needle) return fields
    return fields.filter((field) =>
      field.title.toLowerCase().includes(needle),
    )
  }, [fields, query])

  function handleRowClick(field: DataField) {
    onOpenChange(false)
    onEditField(field)
  }

  function handleToggleVisibility(field: DataField, nextVisible: boolean) {
    if (field.isPrimary) return
    onToggleFieldVisibility(field.name, nextVisible)
  }

  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--field-config"
      takeFocus
      active={hiddenFieldNames.size > 0}
      icon={<Settings2 className="size-4" />}
      label={t('toolbar.fields')}
      title={
        hiddenFieldNames.size
          ? t('toolbar.customizeFieldHidden', { count: hiddenFieldNames.size })
          : t('toolbar.customizeField')
      }
      badge={hiddenFieldNames.size}
      testId="ktable-toolbar-fields"
      menuTestId="ktable-toolbar-fields-menu"
    >
      <div className="data-inline-field-config-search">
        <TextInput
          prefix={<Search size={16} />}
          wrapperClassName="min-w-0 flex-1"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={t('toolbar.searchPlaceholder')}
          aria-label={t('toolbar.searchPlaceholder')}
        />
        {hiddenFieldNames.size ? (
          <Button variant="link" size="2xs" onClick={onResetHiddenFields}>
            {t('toolbar.showAll')}
          </Button>
        ) : null}
      </div>
      <div className="data-inline-field-config-list">
        {filteredFields.length === 0 ? (
          <div className="data-inline-field-config-empty">{t('toolbar.noFields')}</div>
        ) : (
          filteredFields.map((field) => {
            const isPrimary = Boolean(field.isPrimary)
            const visible = !hiddenFieldNames.has(field.name)
            return (
              <div
                key={field.id}
                className="data-inline-field-config-row"
                role="button"
                tabIndex={0}
                onClick={() => handleRowClick(field)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault()
                    handleRowClick(field)
                  }
                }}
              >
                <span className="data-inline-field-config-icon">
                  {getFieldIcon(field)}
                </span>
                <span
                  className="data-inline-field-config-title"
                  title={field.title}
                >
                  {field.title}
                </span>
                <span
                  className="data-inline-field-config-actions"
                  onClick={(event) => event.stopPropagation()}
                  // The row's Enter and Space open the field; those of its buttons and menu are theirs.
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' || event.key === ' ') event.stopPropagation()
                  }}
                >
                  {isPrimary ? (
                    <span
                      className="data-inline-field-config-lock"
                      title={t('toolbar.primaryField')}
                    >
                      <Lock className="size-3.5" />
                    </span>
                  ) : (
                    <IconButton
                      icon={visible ? Eye : EyeOff}
                      label={visible ? t('toolbar.hideField') : t('toolbar.showField')}
                      size="2xs"
                      onClick={(event) => {
                        event.stopPropagation()
                        handleToggleVisibility(field, !visible)
                      }}
                    />
                  )}
                  <FieldConfigRowMenu
                    field={field}
                    isPrimary={isPrimary}
                    busy={busy}
                    visible={visible}
                    onEdit={(target) => {
                      onOpenChange(false)
                      onEditField(target)
                    }}
                    onDuplicate={onDuplicateField}
                    onToggleVisibility={handleToggleVisibility}
                    onDelete={onDeleteField}
                  />
                </span>
              </div>
            )
          })
        )}
      </div>
      <Button
        variant="ghost"
        size="sm"
        className="data-inline-field-config-add"
        onClick={() => {
          onOpenChange(false)
          onOpenAddField()
        }}
      >
        <Plus className="size-4" />
        {t('toolbar.addField')}
      </Button>
    </ToolbarPopover>
  )
}

export function TableEditorCoverControl({
  coverField,
  coverFieldName,
  coverFields,
  open,
  onOpenChange,
  onCoverFieldNameChange,
  onResetCoverField,
}: {
  coverField: DataField | null
  coverFieldName: string
  coverFields: DataField[]
  open: boolean
  onOpenChange: (open: boolean) => void
  onCoverFieldNameChange: (value: string) => void
  onResetCoverField: () => void
}) {
  const { t } = useTranslation('table')
  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--cover"
      active={Boolean(coverField)}
      icon={<GalleryHorizontalEnd className="size-4" />}
      label={t('toolbar.coverField')}
      title={coverField ? t('toolbar.coverWithField', { title: coverField.title }) : t('toolbar.coverField')}
    >
      <div className="data-inline-toolbar-menu-head">
        <strong>{t('toolbar.galleryCover')}</strong>
        <Button variant="link" size="2xs" onClick={onResetCoverField}>
          {t('toolbar.auto')}
        </Button>
      </div>
      <div className="data-inline-toolbar-form">
        <Select
          value={coverFieldName}
          onChange={(event) => onCoverFieldNameChange(event.target.value)}
        >
          <option value="">{t('toolbar.autoCover')}</option>
          {coverFields.map((field) => (
            <option key={field.id} value={field.name}>
              {field.title}
            </option>
          ))}
        </Select>
        <p className="data-inline-toolbar-hint">
          {t('toolbar.coverHint')}
        </p>
      </div>
    </ToolbarPopover>
  )
}

const rowHeightOptions: { value: GridRowHeightKey; labelKey: string }[] = [
  { value: 'short', labelKey: 'toolbar.rowHeight.short' },
  { value: 'medium', labelKey: 'toolbar.rowHeight.medium' },
  { value: 'tall', labelKey: 'toolbar.rowHeight.tall' },
  { value: 'extraTall', labelKey: 'toolbar.rowHeight.extraTall' },
]

export function TableEditorRowHeightControl({
  rowHeightKey,
  open,
  onOpenChange,
  onRowHeightKeyChange,
}: {
  rowHeightKey: GridRowHeightKey
  open: boolean
  onOpenChange: (open: boolean) => void
  onRowHeightKeyChange: (value: GridRowHeightKey) => void
}) {
  const { t } = useTranslation('table')
  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--row-height"
      active={false}
      icon={<Rows3 className="size-4" />}
      label={t('toolbar.rowHeightLabel')}
      testId="ktable-toolbar-row-height"
      menuTestId="ktable-toolbar-row-height-menu"
    >
      <div className="data-inline-toolbar-menu-head">
        <strong>{t('toolbar.rowHeightLabel')}</strong>
      </div>
      <RadioGroup<GridRowHeightKey>
        className="data-inline-check-list"
        label={t('toolbar.rowHeightLabel')}
        name="row-height"
        value={rowHeightKey}
        options={rowHeightOptions.map((option) => ({ value: option.value, label: t(option.labelKey) }))}
        onChange={(value) => {
          onRowHeightKeyChange(value)
          onOpenChange(false)
        }}
      />
    </ToolbarPopover>
  )
}

export function TableEditorFreezeControl({
  fields,
  frozenColumnCount,
  open,
  onOpenChange,
  onFrozenColumnCountChange,
}: {
  fields: DataField[]
  frozenColumnCount: number
  open: boolean
  onOpenChange: (open: boolean) => void
  onFrozenColumnCountChange: (count: number) => void
}) {
  const { t } = useTranslation('table')
  const maxFreeze = Math.max(0, Math.min(fields.length, 5))
  const active = frozenColumnCount > 0
  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--freeze"
      active={active}
      icon={<Pin className="size-4" />}
      label={t('toolbar.freeze')}
      title={active ? t('toolbar.freezeColumnsCount', { count: frozenColumnCount }) : t('toolbar.freezeColumns')}
      badge={frozenColumnCount}
      testId="ktable-toolbar-freeze"
      menuTestId="ktable-toolbar-freeze-menu"
    >
      <div className="data-inline-toolbar-menu-head">
        <strong>{t('toolbar.freezeColumns')}</strong>
      </div>
      <RadioGroup
        className="data-inline-check-list"
        label={t('toolbar.freezeColumns')}
        name="freeze-count"
        value={String(frozenColumnCount)}
        options={Array.from({ length: maxFreeze + 1 }, (_, idx) => ({
          value: String(idx),
          label: idx === 0 ? t('toolbar.freezeNone') : t('toolbar.freezeColumnsCount', { count: idx }),
        }))}
        onChange={(value) => {
          onFrozenColumnCountChange(Number(value))
          onOpenChange(false)
        }}
      />
    </ToolbarPopover>
  )
}

function generateSortItemId() {
  return `sort_${Math.random().toString(36).slice(2, 10)}`
}

function generateGroupItemId() {
  return `group_${Math.random().toString(36).slice(2, 10)}`
}

function reorderArray<T>(items: T[], from: number, to: number): T[] {
  if (from === to || from < 0 || to < 0 || from >= items.length || to >= items.length) {
    return items
  }
  const next = items.slice()
  const [moved] = next.splice(from, 1)
  next.splice(to, 0, moved)
  return next
}

export function TableEditorMultiSortControl({
  fields,
  sortItems,
  open,
  onOpenChange,
  onSortItemsChange,
}: {
  fields: DataField[]
  sortItems: DataInlineSortItem[]
  open: boolean
  onOpenChange: (open: boolean) => void
  onSortItemsChange: (items: DataInlineSortItem[]) => void
}) {
  const { t } = useTranslation('table')
  const [dragIndex, setDragIndex] = useState<number | null>(null)
  const fieldByName = new Map(fields.map((field) => [field.name, field]))
  const summary = sortItems.length === 0 ? t('toolbar.sort') : t('toolbar.sortCount', { count: sortItems.length })

  function addRule() {
    const usedNames = new Set(sortItems.map((item) => item.fieldName))
    const next = fields.find((field) => !usedNames.has(field.name)) || fields[0]
    if (!next) return
    onSortItemsChange([
      ...sortItems,
      { id: generateSortItemId(), fieldName: next.name, direction: 'ascending' },
    ])
  }
  function removeRule(index: number) {
    onSortItemsChange(sortItems.filter((_, idx) => idx !== index))
  }
  function updateRule(index: number, patch: Partial<DataInlineSortItem>) {
    onSortItemsChange(
      sortItems.map((item, idx) => (idx === index ? { ...item, ...patch } : item)),
    )
  }
  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--sort"
      active={sortItems.length > 0}
      icon={<ArrowUpDown className="size-4" />}
      label={t('toolbar.sort')}
      title={summary}
      badge={sortItems.length}
      testId="ktable-toolbar-sort"
      menuTestId="ktable-toolbar-sort-menu"
      menuClassName="data-inline-toolbar-menu--rules"
    >
      <div className="data-inline-toolbar-menu-head">
        <strong>{t('toolbar.sortRecords')}</strong>
        {sortItems.length > 0 ? (
          <Button variant="link" size="2xs" onClick={() => onSortItemsChange([])}>
            {t('toolbar.clearAll')}
          </Button>
        ) : null}
      </div>
      <div className="data-inline-sort-list">
        {sortItems.map((item, index) => {
          const currentField = fieldByName.get(item.fieldName)
          const directionLabelKeys = getSortDirectionLabelKeys(currentField?.kind ?? 'text')
          return (
            <div
              key={item.id}
              className={cn('data-inline-sort-row', dragIndex === index && 'is-dragging')}
              draggable
              onDragStart={() => setDragIndex(index)}
              onDragOver={(event) => {
                event.preventDefault()
                if (dragIndex !== null && dragIndex !== index) {
                  onSortItemsChange(reorderArray(sortItems, dragIndex, index))
                  setDragIndex(index)
                }
              }}
              onDragEnd={() => setDragIndex(null)}
            >
              <span className="data-inline-sort-handle" aria-hidden>
                <GripVertical className="size-3" />
              </span>
              <MenuSelect
                className="data-inline-sort-field"
                width="100%"
                value={item.fieldName}
                options={fields.map((field) => ({ value: field.name, label: field.title, icon: fieldIconComponent(field) }))}
                onChange={(fieldName) => updateRule(index, { fieldName: fieldName })}
                label={t('toolbar.sortField')}
                testId={`ktable-sort-field-${index}`}
              />
              <Select
                className="data-inline-sort-direction"
                value={item.direction}
                onChange={(event) =>
                  updateRule(index, { direction: event.target.value as SortDirection })
                }
                aria-label={t('toolbar.sortDirection')}
              >
                <option value="ascending">{t(directionLabelKeys.asc)}</option>
                <option value="descending">{t(directionLabelKeys.desc)}</option>
              </Select>
              <IconButton
                icon={Trash2}
                label={t('toolbar.removeSort')}
                size="sm"
                onClick={() => removeRule(index)}
              />
            </div>
          )
        })}
      </div>
      <Button
        variant="ghost"
        size="2xs"
        className="data-inline-sort-add-link"
        onClick={addRule}
        disabled={sortItems.length >= fields.length || fields.length === 0}
      >
        <Plus className="size-3.5" />
        {t('toolbar.addAnotherSort')}
      </Button>
    </ToolbarPopover>
  )
}

export function TableEditorMultiGroupControl({
  groupableFields,
  groupItems,
  open,
  onOpenChange,
  onGroupItemsChange,
}: {
  groupableFields: DataField[]
  groupItems: DataInlineGroupItem[]
  open: boolean
  onOpenChange: (open: boolean) => void
  onGroupItemsChange: (items: DataInlineGroupItem[]) => void
}) {
  const { t } = useTranslation('table')
  const [dragIndex, setDragIndex] = useState<number | null>(null)
  const fieldByName = new Map(groupableFields.map((field) => [field.name, field]))
  const summary =
    groupItems.length === 0
      ? t('toolbar.groupBy')
      : t('toolbar.groupByCount', { count: groupItems.length })

  function addRule() {
    const usedNames = new Set(groupItems.map((item) => item.fieldName))
    const next = groupableFields.find((field) => !usedNames.has(field.name)) || groupableFields[0]
    if (!next) return
    onGroupItemsChange([
      ...groupItems,
      { id: generateGroupItemId(), fieldName: next.name, direction: 'ascending' },
    ])
  }
  function removeRule(index: number) {
    onGroupItemsChange(groupItems.filter((_, idx) => idx !== index))
  }
  function updateRule(index: number, patch: Partial<DataInlineGroupItem>) {
    onGroupItemsChange(
      groupItems.map((item, idx) => (idx === index ? { ...item, ...patch } : item)),
    )
  }
  return (
    <ToolbarPopover
      open={open}
      onOpenChange={onOpenChange}
      buttonClassName="data-inline-toolbar-group--group"
      active={groupItems.length > 0}
      icon={<Group className="size-4" />}
      label={t('toolbar.group')}
      title={summary}
      badge={groupItems.length}
      testId="ktable-toolbar-group"
      menuTestId="ktable-toolbar-group-menu"
      menuClassName="data-inline-toolbar-menu--rules"
    >
      <div className="data-inline-toolbar-menu-head">
        <strong>{t('toolbar.groupRecords')}</strong>
        {groupItems.length > 0 ? (
          <Button variant="link" size="2xs" onClick={() => onGroupItemsChange([])}>
            {t('toolbar.clearAll')}
          </Button>
        ) : null}
      </div>
      <div className="data-inline-sort-list">
        {groupItems.map((item, index) => {
          const currentField = fieldByName.get(item.fieldName)
          const directionLabelKeys = getSortDirectionLabelKeys(currentField?.kind ?? 'text')
          return (
            <div
              key={item.id}
              className={cn('data-inline-sort-row', dragIndex === index && 'is-dragging')}
              draggable
              onDragStart={() => setDragIndex(index)}
              onDragOver={(event) => {
                event.preventDefault()
                if (dragIndex !== null && dragIndex !== index) {
                  onGroupItemsChange(reorderArray(groupItems, dragIndex, index))
                  setDragIndex(index)
                }
              }}
              onDragEnd={() => setDragIndex(null)}
            >
              <span className="data-inline-sort-handle" aria-hidden>
                <GripVertical className="size-3" />
              </span>
              <MenuSelect
                className="data-inline-sort-field"
                width="100%"
                value={item.fieldName}
                options={groupableFields.map((field) => ({ value: field.name, label: field.title, icon: fieldIconComponent(field) }))}
                onChange={(fieldName) => updateRule(index, { fieldName: fieldName })}
                label={t('toolbar.groupField')}
                testId={`ktable-group-field-${index}`}
              />
              <Select
                className="data-inline-sort-direction"
                value={item.direction}
                onChange={(event) =>
                  updateRule(index, { direction: event.target.value as SortDirection })
                }
                aria-label={t('toolbar.groupDirection')}
              >
                <option value="ascending">{t(directionLabelKeys.asc)}</option>
                <option value="descending">{t(directionLabelKeys.desc)}</option>
              </Select>
              <IconButton
                icon={Trash2}
                label={t('toolbar.removeGroup')}
                size="sm"
                onClick={() => removeRule(index)}
              />
            </div>
          )
        })}
      </div>
      <Button
        variant="ghost"
        size="2xs"
        className="data-inline-sort-add-link"
        onClick={addRule}
        disabled={groupItems.length >= groupableFields.length || groupableFields.length === 0}
      >
        <Plus className="size-3.5" />
        {t('toolbar.addAnotherGroup')}
      </Button>
    </ToolbarPopover>
  )
}
