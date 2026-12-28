import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ChevronDownIcon as ChevronDown, CopyIcon as Copy, PencilIcon as Pencil, PlusIcon as Plus, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import type { DataView } from '../../types/dataDocument'
import {
  getViewIcon,
  getViewTypeLabelKey,
  normalizeLegacyViewTitle,
  type DataInlineViewMode,
  viewIconComponent,
  viewTypeOptions,
} from '../lib/tableEditorShared'
import { Button, IconButton, MenuButton, MenuItem, MenuSeparator } from '@kition/base/editor'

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
  // The view whose name is being edited in place of the drop-down (from its menu or F2).
  const [renaming, setRenaming] = useState<number | null>(null)
  const titleOf = (view: DataView) => normalizeLegacyViewTitle(view, t) || t(getViewTypeLabelKey(view.kind))
  const active = tableViews.find((view) => view.id === activeViewId) ?? tableViews[0] ?? null
  const label = active ? titleOf(active) : ''
  const canRename = (view: DataView | null): view is DataView => Boolean(view) && !readOnly && !busy && !view?.locked

  // The views of the table: one drop-down named by the open view (its icon, its name, ▾), whose
  // menu lists every view (the open one checked) and the open view's actions; then a small add
  // button for a new view.
  return (
    <div className="data-inline-header-left" data-testid="ktable-view-tabs">
      {active && renaming === active.id ? (
        <ViewNameField
          view={active}
          title={label}
          label={t('toolbar.viewName')}
          onDone={(text) => {
            setRenaming(null)
            const next = text?.trim()
            if (next && next !== label) onRenameView(active.id, next)
          }}
        />
      ) : active ? (
        <MenuButton
          portal
          label={t('header.views')}
          menuTestId="ktable-view-menu"
          trigger={({ open, toggle }) => (
            <Button
              variant="ghost"
              size="sm"
              className="data-inline-view-switcher"
              aria-haspopup="menu"
              aria-expanded={open}
              title={t('toolbar.switchView')}
              onClick={toggle}
              onKeyDown={(event) => {
                if (event.key !== 'F2' || !canRename(active)) return
                event.preventDefault()
                setRenaming(active.id)
              }}
              data-testid="ktable-view-switcher"
            >
              {getViewIcon(active.kind)}
              <span className="data-inline-view-switcher-label">{label}</span>
              <ChevronDown className="data-inline-view-switcher-chevron size-3.5" aria-hidden />
            </Button>
          )}
        >
          {tableViews.map((view) => (
            <MenuItem
              key={view.id}
              icon={viewIconComponent(view.kind)}
              label={titleOf(view)}
              checked={view.id === active.id}
              onSelect={() => onSelectView(view.id)}
              testId={`data-view-option-${view.id}`}
            />
          ))}
          {readOnly ? null : (
            <>
              <MenuSeparator />
              <MenuItem icon={Pencil} label={t('viewMenu.rename')} disabled={busy || active.locked} onSelect={() => setRenaming(active.id)} testId="data-view-rename" />
              <MenuItem icon={Copy} label={t('viewMenu.duplicate')} disabled={busy} onSelect={() => onDuplicateView(active.id)} testId="data-view-duplicate" />
              <MenuItem
                icon={Trash2}
                label={t('viewMenu.delete')}
                tone="danger"
                disabled={busy || active.locked || tableViews.length < 2}
                title={tableViews.length < 2 ? t('viewMenu.keepOne') : undefined}
                onSelect={() => onDeleteView(active.id)}
                testId="data-view-delete"
              />
            </>
          )}
        </MenuButton>
      ) : null}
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
              size="sm"
              aria-haspopup="menu"
              aria-expanded={open}
              onClick={toggle}
              disabled={busy}
            />
          )}
        >
          {viewTypeOptions.map((item) => (
            <MenuItem key={item.kind} icon={viewIconComponent(item.kind)} label={t(item.labelKey)} onSelect={() => onCreateView(item.kind)} />
          ))}
        </MenuButton>
      </div>}
    </div>
  )
}

/** The open view's name, edited where its drop-down was: Enter or leaving keeps it, Escape does not. */
function ViewNameField({ view, title, label, onDone }: { view: DataView; title: string; label: string; onDone: (text: string | null) => void }) {
  const input = useRef<HTMLInputElement>(null)
  const done = useRef(false)
  const finish = (text: string | null) => {
    if (done.current) return
    done.current = true
    onDone(text)
  }
  useEffect(() => {
    input.current?.focus()
    input.current?.select()
  }, [])
  return (
    <input
      ref={input}
      className="data-inline-view-rename"
      defaultValue={title}
      aria-label={label}
      data-testid={`data-view-rename-${view.id}`}
      onBlur={(event) => finish(event.currentTarget.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault()
          finish(event.currentTarget.value)
        } else if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          finish(null)
        }
      }}
    />
  )
}
