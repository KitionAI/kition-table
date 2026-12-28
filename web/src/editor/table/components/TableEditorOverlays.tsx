import { useRef, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { ArrowDownIcon as ArrowDown, ArrowUpIcon as ArrowUp, CopyIcon as Copy, RotateCcwClockIcon as History, ImageIcon, LayoutTemplateIcon as LayoutTemplate, Link2Icon as Link2, MessageSquarePlusIcon as MessageSquarePlus, SendIcon as Send, SparklesIcon as Sparkles, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import type { DataRecord } from '../../types/dataDocument'
import { cn } from '../../../lib/cn'
import { Button, ContextMenu, MenuItem, MenuSeparator } from '@kition/base/editor'
import { AnchoredPanel, MenuCountItem } from '@kition/tessera/ui'

/**
 * A toolbar button that opens a panel under it (the filter, sort, group, fields, row height,
 * freeze and cover settings): a Tessera ghost Button (its icon and short label; while its setting
 * is in use, in the soft primary tint with a count badge) and an AnchoredPanel on Tessera's layer
 * stack, drawn at the end of the page. The button toggles it; a press outside it, its button and
 * the menus opened from it closes it, and so does Escape: first any menu open in it, then the
 * panel. The keyboard stays where it is as it opens; an Escape with the focus in it gives the focus
 * back to the button (escapeToAnchor). The Escape that closes it is not the editor's too (in Focus
 * it would leave Focus as well).
 */
export function ToolbarPopover({
  open,
  onOpenChange,
  buttonClassName,
  menuClassName,
  active,
  icon,
  label,
  title,
  badge,
  children,
  align = 'left',
  testId,
  menuTestId,
  takeFocus,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  buttonClassName: string
  menuClassName?: string
  active: boolean
  icon: ReactNode
  /** The button's short name (hidden in a narrow toolbar). */
  label: string
  /** What the setting is now ("Sort (2)", "Filter by Status"): the button's name and tooltip; `label` by default. */
  title?: string
  /** A count shown beside the label while the setting is in use (2 sorts, 3 hidden fields). */
  badge?: number
  children: ReactNode
  align?: 'left' | 'right'
  testId?: string
  menuTestId?: string
  /** The panel's first control takes the focus as it opens (a search box), and gives it back to the button. */
  takeFocus?: boolean
}) {
  const buttonRef = useRef<HTMLButtonElement | null>(null)

  return (
    <div className="data-inline-toolbar-popover">
      <Button
        ref={buttonRef}
        variant="ghost"
        size="sm"
        className={cn('data-inline-toolbar-group', buttonClassName, active && 'is-active', open && 'is-open')}
        onClick={() => onOpenChange(!open)}
        aria-label={title || label || undefined}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={title || label || undefined}
        data-testid={testId}
      >
        {icon}
        {label ? <span className="data-inline-toolbar-group-label">{label}</span> : null}
        {badge ? <span className="data-inline-toolbar-badge" aria-hidden="true">{badge}</span> : null}
      </Button>
      <AnchoredPanel
        open={open}
        anchor={buttonRef}
        side="below"
        align={align === 'right' ? 'end' : 'start'}
        offset={8}
        label={title || label || undefined}
        className={cn('data-inline-toolbar-menu', menuClassName)}
        testId={menuTestId}
        takeFocus={takeFocus}
        escapeToAnchor
        onClose={() => onOpenChange(false)}
      >
        {children}
      </AnchoredPanel>
    </div>
  )
}

export function DataRecordContextMenu({
  readOnly = false,
  record,
  position,
  busy,
  canInsert,
  canRegenerateAI,
  onClose,
  onInsertAbove,
  onInsertBelow,
  onDuplicate,
  onCopyURL,
  onCopyImage,
  onHistory,
  onAddToChat,
  onCreateDesign,
  onRegenerateAI,
  onNewComment,
  onDelete,
}: {
  readOnly?: boolean
  record: DataRecord
  position: { x: number; y: number }
  busy: boolean
  canInsert: boolean
  canRegenerateAI: boolean
  onClose: () => void
  onInsertAbove: (count: number) => void
  onInsertBelow: (count: number) => void
  onDuplicate: () => void
  onCopyURL: () => void
  onCreateDesign?: () => void
  onCopyImage?: () => void
  onHistory: () => void
  onAddToChat: () => void
  onRegenerateAI: () => void
  /** New Comment on the selected cells (or this record's cell): for a person who may comment. */
  onNewComment?: () => void
  onDelete: () => void
}) {
  const { t } = useTranslation('table')
  const insertOff = busy || !canInsert
  // A choice closes the menu (MenuItem, MenuCountItem), then runs; Escape, a press outside, a wheel
  // outside, a resize or the window losing focus close it too, and the focus goes back where it
  // was (the grid). The menu takes Escape on its rows, so it is not the editor's as well (in Focus
  // it would leave Focus). The count rows run with the count in their box (1 to 50).
  return (
    <ContextMenu at={position} onClose={onClose} label={t('drawer.recordId', { id: record.id })} testId="ktable-record-menu" closeOnViewChange>
      {!readOnly && <>
        <MenuCountItem icon={ArrowUp} before={t('recordMenu.insert')} after={t('recordMenu.recordAbove')} label={t('recordMenu.insertAboveCount')} min={1} max={50} disabled={insertOff} onSelect={onInsertAbove} testId="ktable-record-menu-insert-above" />
        <MenuCountItem icon={ArrowDown} before={t('recordMenu.insert')} after={t('recordMenu.recordBelow')} label={t('recordMenu.insertBelowCount')} min={1} max={50} disabled={insertOff} onSelect={onInsertBelow} testId="ktable-record-menu-insert-below" />
        <MenuSeparator />
        <MenuItem icon={Copy} label={t('recordMenu.duplicateRecord')} disabled={busy} onSelect={onDuplicate} />
      </>}
      <MenuItem icon={Link2} label={t('recordMenu.copyRecordUrl')} disabled={busy} onSelect={onCopyURL} />
      {onCopyImage ? <MenuItem icon={ImageIcon} label={t('recordMenu.copyImage')} disabled={busy} onSelect={onCopyImage} /> : null}
      <MenuSeparator />
      <MenuItem icon={History} label={t('recordMenu.showHistory')} disabled={busy} onSelect={onHistory} />
      <MenuItem icon={Send} label={t('recordMenu.addToChat')} disabled={busy} onSelect={onAddToChat} />
      {onCreateDesign ? <MenuItem icon={LayoutTemplate} label={t('recordMenu.createDesign')} disabled={busy} onSelect={onCreateDesign} /> : null}
      {canRegenerateAI ? <MenuItem icon={Sparkles} label={t('recordMenu.regenerateAiFields')} disabled={busy} onSelect={onRegenerateAI} /> : null}
      {onNewComment ? <>
        <MenuSeparator />
        <MenuItem icon={MessageSquarePlus} label={t('recordMenu.newComment')} onSelect={onNewComment} testId="ktable-record-menu-comment" />
      </> : null}
      {!readOnly && <>
        <MenuSeparator />
        <MenuItem icon={Trash2} label={t('recordMenu.deleteRecord')} tone="danger" disabled={busy} onSelect={onDelete} />
      </>}
    </ContextMenu>
  )
}
