import { useTranslation } from 'react-i18next'
import { ArrowDownAZIcon as ArrowDownAZ, ArrowLeftFromLineIcon as ArrowLeftFromLine, ArrowRightFromLineIcon as ArrowRightFromLine, CopyIcon as Copy, DownloadIcon as Download, EyeOffIcon as EyeOff, FunnelIcon as Filter, GroupIcon as Group, MessageSquarePlusIcon as MessageSquarePlus, PencilIcon as Pencil, PinOffIcon as PinOff, SendIcon as Send, SparklesIcon as Sparkles, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import type { DataField } from '../../types/dataDocument'
import { ContextMenu, MenuItem, MenuSeparator } from '@kition/base/editor'

type Position = { x: number; y: number }

export function TableColumnHeaderMenu({
  readOnly = false,
  menu,
  field,
  busy,
  onClose,
  onEditField,
  onDuplicateField,
  onRunAIBatch,
  onDownloadAllFiles,
  onAddColumnToChat,
  onInsertField,
  onAddFilterForField,
  onAddSortForField,
  onSetGroupField,
  onFreezeUpTo,
  onHideField,
  onDeleteField,
  onNewComment,
}: {
  readOnly?: boolean
  menu: Position | null
  field: DataField | null
  busy: boolean
  onClose: () => void
  onEditField: (field: DataField) => void
  onDuplicateField: (field: DataField) => void
  /** Runs the AI field over its records; without it (no model in the app), no run shows. */
  onRunAIBatch?: (field: DataField) => void
  onDownloadAllFiles?: (field: DataField) => void
  onAddColumnToChat: (field: DataField) => void
  onInsertField: (side: 'before' | 'after', anchor: DataField) => void
  onAddFilterForField: (field: DataField) => void
  onAddSortForField: (field: DataField) => void
  onSetGroupField: (field: DataField) => void
  onFreezeUpTo: (field: DataField) => void
  onHideField: (field: DataField) => void
  onDeleteField: (field: DataField) => void
  /** New Comment on the whole field: for a person who may comment, in the grid. */
  onNewComment?: (field: DataField) => void
}) {
  const { t } = useTranslation('table')
  if (!menu || !field) return null

  const aiEnabled = Boolean(field.aiConfig?.enabled)
  const isAttachment = field.kind === 'attachment'
  const isPrimary = Boolean(field.isPrimary)

  // A choice closes the menu (MenuItem), then runs; Escape, a press outside, a wheel outside, a
  // resize or the window losing focus close it too. The menu takes Escape on its rows, so it is not
  // the editor's as well (in Focus it would leave Focus).
  return (
    <ContextMenu at={menu} onClose={onClose} label={field.title} testId="ktable-column-header-menu" closeOnViewChange>
      {!readOnly && <>
        <MenuItem icon={Pencil} label={t('columnMenu.editField')} disabled={busy} onSelect={() => onEditField(field)} />
        <MenuItem icon={Copy} label={t('columnMenu.duplicateField')} disabled={busy} onSelect={() => onDuplicateField(field)} />
        {aiEnabled || (isAttachment && onDownloadAllFiles) ? <MenuSeparator /> : null}
        {aiEnabled && onRunAIBatch ? (
          <MenuItem icon={Sparkles} label={t('columnMenu.generate')} disabled={busy} onSelect={() => onRunAIBatch(field)} />
        ) : null}
      </>}
      {isAttachment && onDownloadAllFiles ? (
        <MenuItem icon={Download} label={t('columnMenu.downloadAllFiles')} disabled={busy} onSelect={() => onDownloadAllFiles(field)} />
      ) : null}
      {aiEnabled || readOnly ? (
        <MenuItem icon={Send} label={t('columnMenu.addToChat')} disabled={busy} onSelect={() => onAddColumnToChat(field)} />
      ) : null}
      {onNewComment ? <MenuItem icon={MessageSquarePlus} label={t('columnMenu.newComment')} onSelect={() => onNewComment(field)} testId="ktable-column-menu-comment" /> : null}
      {!readOnly && <>
        <MenuSeparator />
        <MenuItem icon={ArrowLeftFromLine} label={t('columnMenu.insertLeft')} disabled={busy} onSelect={() => onInsertField('before', field)} />
        <MenuItem icon={ArrowRightFromLine} label={t('columnMenu.insertRight')} disabled={busy} onSelect={() => onInsertField('after', field)} />
        <MenuSeparator />
        <MenuItem icon={Filter} label={t('columnMenu.filterByField')} disabled={busy} onSelect={() => onAddFilterForField(field)} />
        <MenuItem icon={ArrowDownAZ} label={t('columnMenu.sortByField')} disabled={busy} onSelect={() => onAddSortForField(field)} />
        <MenuItem icon={Group} label={t('columnMenu.groupByField')} disabled={busy} onSelect={() => onSetGroupField(field)} />
        <MenuItem icon={PinOff} label={t('columnMenu.freezeUpToField')} disabled={busy} onSelect={() => onFreezeUpTo(field)} />
        <MenuSeparator />
        <MenuItem icon={EyeOff} label={t('columnMenu.hideField')} disabled={busy || isPrimary} onSelect={() => onHideField(field)} />
        <MenuItem icon={Trash2} label={t('columnMenu.deleteField')} tone="danger" disabled={busy || isPrimary} onSelect={() => onDeleteField(field)} />
      </>}
    </ContextMenu>
  )
}
