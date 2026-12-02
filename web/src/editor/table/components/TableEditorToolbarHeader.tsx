import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CopyIcon as Copy, EllipsisIcon as MoreHorizontal, PencilIcon as Pencil, PlusIcon as Plus, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import type { DataView } from '../../types/dataDocument'
import {
  getViewIcon,
  getViewTypeLabelKey,
  normalizeLegacyViewTitle,
  type DataInlineViewMode,
  viewIconComponent,
  viewTypeOptions,
} from '../lib/tableEditorShared'
import { cn } from '../../../lib/cn'
import { IconButton, MenuButton, MenuItem } from '@kition/sdk/editor'
import { Tabs } from '@kition/tessera/ui'

export function TableEditorToolbarHeader({
  readOnly = false,
  tableViews,
  activeViewId,
  onSelectView,
  viewCreateOpen,
  onToggleViewCreate,
  onCloseViewCreate,
  onCreateView,
  onRenameView,
  onDuplicateView,
  onDeleteView,
  busy,
}: {
  readOnly?: boolean
  tableViews: DataView[]
  activeViewId: number | null
  onSelectView: (viewId: number) => void
  viewCreateOpen: boolean
  onToggleViewCreate: () => void
  onCloseViewCreate: () => void
  onCreateView: (type: DataInlineViewMode) => void
  onRenameView: (viewId: number, nextTitle: string) => void
  onDuplicateView: (viewId: number) => void
  onDeleteView: (viewId: number) => void
  busy: boolean
}) {
  const { t } = useTranslation('table')
  // The view whose name is being edited in its tab (from its menu, a double-click or F2).
  const [renaming, setRenaming] = useState<number | null>(null)
  const titleOf = (view: DataView) => normalizeLegacyViewTitle(view, t) || t(getViewTypeLabelKey(view.type))

  // The left part of the editor's one row (TableEditorToolbar): the views, then the add-view button.
  return (
    <div className="data-inline-header-left" data-testid="ktable-view-tabs">
      {/* The table's views, a Tessera navigation tab row: each view a button in the Tab order, the
          open one aria-current="page" with its menu button inside its tab; a view is renamed in its
          tab. The open view keeps Table's primary tint (app.css). */}
      <Tabs
        navigation
        size="2xs"
        label={t('header.views')}
        className="data-inline-view-tabs"
        activeKey={activeViewId == null ? undefined : String(activeViewId)}
        onChange={(key) => onSelectView(Number(key))}
        items={tableViews.map((view) => {
          const active = activeViewId === view.id
          const label = titleOf(view)
          return {
            key: String(view.id),
            text: label,
            label: (
              <>
                {getViewIcon(view.type)}
                <span>{label}</span>
              </>
            ),
            className: cn('data-inline-view-tab', active && 'is-active'),
            action: active && !readOnly ? (
              <ViewMenu
                view={view}
                label={label}
                canDelete={tableViews.length > 1}
                busy={busy}
                onRename={() => setRenaming(view.id)}
                onDuplicate={onDuplicateView}
                onDelete={onDeleteView}
              />
            ) : undefined,
          }
        })}
        renaming={renaming == null ? null : String(renaming)}
        onRenameRequest={readOnly ? undefined : (key) => {
          const view = tableViews.find((one) => String(one.id) === key)
          if (view && !busy && !view.locked) setRenaming(view.id)
        }}
        onRename={(key, text) => {
          setRenaming(null)
          const view = tableViews.find((one) => String(one.id) === key)
          const next = text?.trim()
          if (view && next && next !== titleOf(view)) onRenameView(view.id, next)
        }}
        renameLabel={t('toolbar.viewName')}
        renameTestId={renaming == null ? undefined : `data-view-rename-${renaming}`}
      />
      {!readOnly && <div className="data-inline-add-view">
        {/* The editor holds whether the menu is open (a view added from elsewhere closes it). */}
        <MenuButton
          portal
          open={viewCreateOpen}
          onOpenChange={(open) => {
            if (open === viewCreateOpen) return
            if (open) onToggleViewCreate()
            else onCloseViewCreate()
          }}
          label={t('header.addView')}
          menuTestId="data-add-view-menu"
          trigger={({ open, toggle }) => (
            <IconButton
              icon={Plus}
              label={t('header.addView')}
              variant="secondary"
              size="sm"
              aria-haspopup="menu"
              aria-expanded={open}
              onClick={toggle}
              disabled={busy}
            />
          )}
        >
          {viewTypeOptions.map((item) => (
            <MenuItem key={item.type} icon={viewIconComponent(item.type)} label={t(item.labelKey)} onSelect={() => onCreateView(item.type)} />
          ))}
        </MenuButton>
      </div>}
    </div>
  )
}

/** The open view's menu: rename (in its tab), duplicate, delete. */
function ViewMenu({
  view,
  label,
  canDelete,
  busy,
  onRename,
  onDuplicate,
  onDelete,
}: {
  view: DataView
  label: string
  canDelete: boolean
  busy: boolean
  onRename: () => void
  onDuplicate: (viewId: number) => void
  onDelete: (viewId: number) => void
}) {
  const { t } = useTranslation('table')
  return (
    <MenuButton
      portal
      label={t('viewMenu.optionsFor', { title: label })}
      trigger={({ open, toggle }) => (
        <IconButton
          icon={MoreHorizontal}
          label={t('viewMenu.open')}
          tooltip="none"
          title={t('viewMenu.optionsFor', { title: label })}
          size="2xs"
          aria-haspopup="menu"
          aria-expanded={open}
          disabled={busy}
          onClick={toggle}
          data-testid={`data-view-menu-${view.id}`}
        />
      )}
    >
      <MenuItem icon={Pencil} label={t('viewMenu.rename')} disabled={busy || view.locked} onSelect={onRename} />
      <MenuItem icon={Copy} label={t('viewMenu.duplicate')} disabled={busy} onSelect={() => onDuplicate(view.id)} />
      <MenuItem
        icon={Trash2}
        label={t('viewMenu.delete')}
        tone="danger"
        disabled={busy || view.locked || !canDelete}
        title={!canDelete ? t('viewMenu.keepOne') : undefined}
        onSelect={() => onDelete(view.id)}
      />
    </MenuButton>
  )
}
