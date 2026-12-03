import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  CopyIcon as Copy,
  EllipsisIcon as MoreHorizontal,
  FilesIcon as Files,
  FunnelIcon as Filter,
  GroupIcon as Group,
  LayoutDashboardIcon as LayoutDashboard,
  ChevronDownIcon as ChevronDown,
  ChevronsLeftIcon as ChevronsLeft,
  ChevronsRightIcon as ChevronsRight,
  PencilIcon as Pencil,
  PinIcon as Pin,
  PlusIcon as Plus,
  Rows3Icon as Rows3,
  SearchIcon as Search,
  Settings2Icon as Settings2,
  ArrowUpDownIcon as ArrowUpDown,
  Table2Icon as Sheet,
  TableIcon as TableGlyph,
  TrashIcon as Trash2,
  CheckIcon as Check,
} from '@kition/tessera/icons/react'
import { useTranslation } from 'react-i18next'
import { IconButton, KitElement, MenuButton, MenuItem, catalogTabs, fileTab, registerCommandIcons, useConfirm, useKitEditor, type FrameTab, type MenuAction, type MenuRow } from '@kition/sdk/editor'
import { createStarterDataDashboard, useTableEditorCommands, type DataImportResult, type TableEditorCommandsStore } from './editor'
import { TableFileImportDialog } from './editor/TableFileImportDialog'
import type { EngineTableDataSource } from './dataSource'
import { addTemplateToDocument } from './templates/addTemplate'
import { TemplateLibraryDialog } from './templates/TemplateLibraryDialog'
import { TableFromFilesDialog, type FromFilesRun } from './TableFromFilesDialog'
import type { TableTemplateDefinition } from './templates/tableTemplates'
import type { Shown } from './shown'
import { FROM_FILES, TABLE_MENUS, VIEW_MENUS, hiddenRow, tablePhrases } from './menus'
import { viewIconComponent, type DataInlineViewMode, type GridRowHeightKey } from './editor/table/lib/tableEditorShared'

const IMPORT_ACCEPT = '.csv,.tsv,.xlsx,text/csv,text/tab-separated-values,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'

/** Where the sidebar's shown or hidden is kept (per kit, across documents). */
const SIDEBAR_KEY = 'kition-table:sidebar'
/** Below this width the sidebar starts hidden (the records need the room); its toggle still shows it. */
const NARROW = '(max-width: 719px)'

type TableBarProps = {
  tables: Array<{ id: number; title: string }>
  dashboards: Array<{ id: string; title: string }>
  shown: Shown | null
  onSelect: (shown: Shown) => void
  source: EngineTableDataSource
  readOnly: boolean
  documentPath: string
  /** Makes a table from files; the bar offers it when given. */
  fromFiles?: FromFilesRun
  /** The table editor's commands, for the menus. */
  commands: TableEditorCommandsStore
}

type TableBarState = TableBarProps & {
  libraryOpen: boolean
  setLibraryOpen: (open: boolean) => void
  importFile: File | null
  setImportFile: (file: File | null) => void
  documentId: number
  chooseImport: (file: File | null) => Promise<void>
  fromFilesOpen: boolean
  setFromFilesOpen: (open: boolean) => void
  sidebarOpen: boolean
  toggleSidebar: () => void
}

const TableBarContext = createContext<TableBarState | null>(null)

function useTableBar() {
  const bar = useContext(TableBarContext)
  if (!bar) throw new Error('The tables bar is drawn inside its TableBar.')
  return bar
}

function storedSidebar() {
  try {
    return localStorage.getItem(SIDEBAR_KEY) !== 'hidden'
  } catch {
    return true
  }
}

function useNarrow() {
  const [narrow, setNarrow] = useState(() => typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia(NARROW).matches)
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return undefined
    const query = window.matchMedia(NARROW)
    const changed = () => setNarrow(query.matches)
    query.addEventListener('change', changed)
    return () => query.removeEventListener('change', changed)
  }, [])
  return narrow
}

/**
 * The state the file's chrome shares: the sidebar of tables and dashboards (`TableSidebar`), the
 * frame's menus (`TableMenus`), the import input (`TableActions`), and the dialogs they open
 * (`TableBarDialogs`, drawn in the frame's body).
 */
export function TableBar({ children, tables, dashboards, shown, onSelect, source, readOnly, documentPath, fromFiles, commands }: TableBarProps & { children: ReactNode }) {
  const [libraryOpen, setLibraryOpen] = useState(false)
  const [importFile, setImportFile] = useState<File | null>(null)
  const [documentId, setDocumentId] = useState(0)
  const [fromFilesOpen, setFromFilesOpen] = useState(false)
  // A read-only document unmounts the dialog, which stops its run; it does not open again by itself.
  useEffect(() => {
    if (readOnly) setFromFilesOpen(false)
  }, [readOnly])
  // The sidebar: shown or hidden as the person last chose (kept per kit); in a narrow window hidden
  // until its toggle shows it, without changing that choice.
  const narrow = useNarrow()
  const [wideOpen, setWideOpen] = useState(storedSidebar)
  const [narrowOpen, setNarrowOpen] = useState(false)
  const sidebarOpen = narrow ? narrowOpen : wideOpen
  const toggleSidebar = useCallback(() => {
    if (narrow) {
      setNarrowOpen((open) => !open)
      return
    }
    setWideOpen((open) => {
      try {
        localStorage.setItem(SIDEBAR_KEY, open ? 'hidden' : 'shown')
      } catch {
        // No storage: the choice holds for this session.
      }
      return !open
    })
  }, [narrow])

  const value = useMemo<TableBarState>(
    () => ({
      tables,
      dashboards,
      shown,
      onSelect,
      source,
      readOnly,
      documentPath,
      fromFiles,
      commands,
      libraryOpen,
      setLibraryOpen,
      importFile,
      setImportFile,
      documentId,
      chooseImport: async (file) => {
        if (!file) return
        setDocumentId((await source.documents.get({ documentId: 0 })).id)
        setImportFile(file)
      },
      fromFilesOpen,
      setFromFilesOpen,
      sidebarOpen,
      toggleSidebar,
    }),
    [tables, dashboards, shown, onSelect, source, readOnly, documentPath, fromFiles, commands, libraryOpen, importFile, documentId, fromFilesOpen, sidebarOpen, toggleSidebar],
  )
  return <TableBarContext.Provider value={value}>{children}</TableBarContext.Provider>
}

/**
 * The document's tables and dashboards, a narrow panel left of the records (KitCommon CM-S9): a
 * heading for each kind, a row each (its icon and name; the one shown in the soft primary tint,
 * aria-current="page"), New table (the template library), and a table's Rename and Delete (its ⋯,
 * or a right-click). Its toggle hides it to a thin strip with the button that shows it again.
 */
export function TableSidebar() {
  const { t } = useTranslation('table')
  const { tables, dashboards, shown, onSelect, readOnly, setLibraryOpen, sidebarOpen, toggleSidebar } = useTableBar()
  const [renaming, setRenaming] = useState<number | null>(null)
  const [menuFor, setMenuFor] = useState<number | null>(null)
  const actions = useTableActions()

  // Hidden, the panel is gone entirely; the toolbar's start shows it again (TableToolbarStart).
  if (!sidebarOpen) return null
  const current = (kind: Shown['kind'], id: number | string) => shown?.kind === kind && shown.id === id
  return (
    <KitElement id="panel:tables">
      <nav className="table-kit-sidebar" aria-label={t('sidebar.label')} data-testid="table-sidebar">
        <div className="table-kit-sidebar-head">
          <span>{t('sidebar.tables')}</span>
          <span className="table-kit-sidebar-head-actions">
            {readOnly ? null : <IconButton icon={Plus} label={t('sidebar.newTable')} size="2xs" onClick={() => setLibraryOpen(true)} data-testid="table-add" />}
            <IconButton icon={ChevronsLeft} label={t('sidebar.hide')} size="2xs" onClick={toggleSidebar} data-testid="table-sidebar-toggle" aria-expanded />
          </span>
        </div>
        <div className="table-kit-sidebar-list" data-testid="table-tabs">
          {tables.map((table) => {
            const selected = current('table', table.id)
            if (renaming === table.id)
              return (
                <NameField
                  key={table.id}
                  title={table.title}
                  label={t('sidebar.tableName')}
                  testId={`table-rename-${table.id}`}
                  onDone={(text) => {
                    setRenaming(null)
                    const next = text?.trim()
                    if (next && next !== table.title) void actions.rename(table.id, next)
                  }}
                />
              )
            return (
              <div
                key={`table-${table.id}`}
                className="table-kit-sidebar-item"
                data-selected={selected || undefined}
                onContextMenu={
                  readOnly
                    ? undefined
                    : (event) => {
                        event.preventDefault()
                        setMenuFor(table.id)
                      }
                }
              >
                <button
                  type="button"
                  className="table-kit-sidebar-row"
                  aria-current={selected ? 'page' : undefined}
                  title={table.title}
                  onClick={() => onSelect({ kind: 'table', id: table.id })}
                  onDoubleClick={readOnly ? undefined : () => setRenaming(table.id)}
                  data-testid={`table-tab-${table.id}`}
                >
                  <Sheet className="table-kit-sidebar-icon" aria-hidden />
                  <span className="table-kit-sidebar-name">{table.title}</span>
                </button>
                {readOnly ? null : (
                  <MenuButton
                    portal
                    align="end"
                    open={menuFor === table.id}
                    onOpenChange={(open) => setMenuFor(open ? table.id : null)}
                    label={t('sidebar.moreFor', { title: table.title })}
                    menuTestId={`table-menu-for-${table.id}`}
                    trigger={({ open, toggle }) => (
                      <IconButton
                        icon={MoreHorizontal}
                        label={t('sidebar.moreFor', { title: table.title })}
                        tooltip="none"
                        size="2xs"
                        className="table-kit-sidebar-more"
                        aria-haspopup="menu"
                        aria-expanded={open}
                        onClick={toggle}
                        data-testid={`table-more-${table.id}`}
                      />
                    )}
                  >
                    <MenuItem icon={Pencil} label={t('sidebar.rename')} onSelect={() => setRenaming(table.id)} testId={`table-rename-row-${table.id}`} />
                    <MenuItem
                      icon={Trash2}
                      label={t('sidebar.delete')}
                      tone="danger"
                      disabled={tables.length < 2}
                      title={tables.length < 2 ? t('sidebar.keepOne') : undefined}
                      onSelect={() => void actions.remove(table.id, table.title)}
                      testId={`table-delete-row-${table.id}`}
                    />
                  </MenuButton>
                )}
              </div>
            )
          })}
          {dashboards.length ? <div className="table-kit-sidebar-head">{t('sidebar.dashboards')}</div> : null}
          {dashboards.map((dashboard) => {
            const selected = current('dashboard', dashboard.id)
            return (
              <div key={`dashboard-${dashboard.id}`} className="table-kit-sidebar-item" data-selected={selected || undefined}>
                <button
                  type="button"
                  className="table-kit-sidebar-row"
                  aria-current={selected ? 'page' : undefined}
                  title={dashboard.title}
                  onClick={() => onSelect({ kind: 'dashboard', id: dashboard.id })}
                  data-testid={`dashboard-tab-${dashboard.id}`}
                >
                  <LayoutDashboard className="table-kit-sidebar-icon" aria-hidden />
                  <span className="table-kit-sidebar-name">{dashboard.title}</span>
                </button>
              </div>
            )
          })}
        </div>
      </nav>
    </KitElement>
  )
}

/** A table's name, edited in its row: Enter or leaving keeps it, Escape does not. */
function NameField({ title, label, testId, onDone }: { title: string; label: string; testId: string; onDone: (text: string | null) => void }) {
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
      className="table-kit-sidebar-rename"
      defaultValue={title}
      aria-label={label}
      data-testid={testId}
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

/** The file's own actions the sidebar and the menus run: rename and delete a table, a new dashboard. */
function useTableActions() {
  const { t } = useTranslation('table')
  const editor = useKitEditor()
  const confirm = useConfirm()
  const { source, tables, shown, onSelect } = useTableBar()
  const failed = useCallback((title: string, error: unknown) => editor.report(title, error), [editor])
  return {
    rename: async (tableId: number, title: string) => {
      try {
        const document = await source.documents.get({ documentId: 0 })
        await source.tables.update({ documentId: document.id, tableId, title })
      } catch (error) {
        failed(t('sidebar.renameFailed'), error)
      }
    },
    remove: async (tableId: number, title: string) => {
      if (tables.length < 2) return
      if (!(await confirm({ message: t('feedback.deleteTableConfirm', { title }), confirmLabel: t('sidebar.delete'), variant: 'danger' }))) return
      try {
        const document = await source.documents.get({ documentId: 0 })
        await source.tables.delete({ documentId: document.id, tableId })
        // The shown table gone, its neighbour shows.
        if (shown?.kind === 'table' && shown.id === tableId) {
          const next = tables.find((table) => table.id !== tableId)
          if (next) onSelect({ kind: 'table', id: next.id })
        }
      } catch (error) {
        failed(t('sidebar.deleteFailed'), error)
      }
    },
    /** A starter dashboard of the table shown (or the first), shown once made. */
    newDashboard: async () => {
      try {
        const document = await source.documents.get({ documentId: 0 })
        const table = document.tables?.find((one) => shown?.kind === 'table' && one.id === shown.id) ?? document.tables?.[0]
        if (!table) return
        const existing = (await source.dashboards.list({ documentId: document.id })).items
        const dashboard = createStarterDataDashboard(table, existing, (key, values) => t(key, values))
        const saved = await source.dashboards.upsert({ documentId: document.id, dashboardId: dashboard.id, ...dashboard })
        onSelect({ kind: 'dashboard', id: saved?.id ?? dashboard.id })
      } catch (error) {
        failed(t('sidebar.dashboardFailed'), error)
      }
    },
  }
}

registerCommandIcons({
  'from-files': Files,
  'duplicate-records': Copy,
  'delete-records': Trash2,
  'search-records': Search,
  'new-record': Plus,
  'new-field': Plus,
  'Insert/New view': TableGlyph,
  'new-view-grid': viewIconComponent('grid'),
  'new-view-gallery': viewIconComponent('gallery'),
  'new-view-kanban': viewIconComponent('kanban'),
  'new-view-calendar': viewIconComponent('calendar'),
  'new-table': Sheet,
  'new-dashboard': LayoutDashboard,
  fields: Settings2,
  filter: Filter,
  sort: ArrowUpDown,
  group: Group,
  freeze: Pin,
  'View/Row height': Rows3,
  sidebar: ChevronsRight,
})

/**
 * The frame's menus (built here, inside the bar's state, for `children` to hand to the frame):
 * File (KitCommon CM-S1) with Table's own row, New Table from Files… (when the host offers it),
 * then Edit, Insert and View (`menus.ts`), their rows run on the table editor shown, the file, or
 * the sidebar. View starts with the table's views, the open one checked.
 */
export function TableMenus({ children }: { children: (tabs: readonly FrameTab[]) => ReactNode }) {
  const { t } = useTranslation('table')
  const editor = useKitEditor()
  const { readOnly, fromFiles, setFromFilesOpen, setLibraryOpen, commands, sidebarOpen, toggleSidebar } = useTableBar()
  const shownEditor = useTableEditorCommands(commands)
  const actions = useTableActions()
  const latestActions = useRef(actions)
  latestActions.current = actions
  const { byId, host } = editor
  const phrase = useMemo(() => tablePhrases(t), [t])

  const onKitCommand = useCallback(
    (command: string) => {
      const name = command.slice('kit:'.length)
      const run = commands.get()?.run
      if (name === 'from-files') setFromFilesOpen(true)
      else if (name === 'new-table') setLibraryOpen(true)
      else if (name === 'new-dashboard') void latestActions.current.newDashboard()
      else if (name === 'sidebar') toggleSidebar()
      else if (!run) return
      else if (name === 'new-record') run({ kind: 'addRecord' })
      else if (name === 'new-field') run({ kind: 'addField' })
      else if (name.startsWith('new-view-')) run({ kind: 'createView', type: name.slice('new-view-'.length) as DataInlineViewMode })
      else if (name.startsWith('row-height-')) run({ kind: 'rowHeight', value: name.slice('row-height-'.length) as GridRowHeightKey })
      else if (name === 'fields') run({ kind: 'panel', panel: 'hidden' })
      else if (name === 'filter' || name === 'sort' || name === 'group' || name === 'freeze') run({ kind: 'panel', panel: name })
      else if (name === 'duplicate-records') run({ kind: 'duplicateSelected' })
      else if (name === 'delete-records') run({ kind: 'deleteSelected' })
      else if (name === 'search-records') run({ kind: 'search' })
    },
    [commands, setFromFilesOpen, setLibraryOpen, toggleSidebar],
  )
  const hidden = useCallback((row: MenuRow) => hiddenRow(row.command, shownEditor, readOnly), [readOnly, shownEditor])
  const checked = useCallback(
    (command: string) => {
      if (command === 'kit:sidebar') return sidebarOpen
      if (command.startsWith('kit:row-height-')) return shownEditor ? shownEditor.rowHeight === command.slice('kit:row-height-'.length) : undefined
      return undefined
    },
    [shownEditor, sidebarOpen],
  )
  // View starts with the table's views: choosing one shows it.
  const views = useMemo<readonly MenuAction[]>(
    () =>
      (shownEditor?.views ?? []).map((view) => ({
        label: view.title,
        // The open view shows a check in place of its type's icon.
        icon: view.id === shownEditor?.activeViewId ? Check : viewIconComponent(view.type),
        onSelect: () => commands.get()?.run({ kind: 'selectView', viewId: view.id }),
        testId: `table-view-row-${view.id}`,
      })),
    [commands, shownEditor],
  )
  const ownKey = Boolean(fromFiles) && !readOnly
  const tabs = useMemo(
    () => [
      fileTab({ byId, host, t: editor.t }, { own: ownKey ? [{ label: phrase(FROM_FILES.label), command: FROM_FILES.command }] : [], onKitCommand }),
      ...catalogTabs(TABLE_MENUS, { phrase, hidden, onKitCommand, checked, view: VIEW_MENUS, before: { View: views } }),
    ],
    [byId, checked, editor.t, hidden, host, onKitCommand, ownKey, phrase, views],
  )
  return <>{children(tabs)}</>
}

/** Every row the menus may draw, for `defineKitUi` (main.tsx): File's own row, then the catalog. */
export const DECLARED_MENUS: readonly MenuRow[] = [{ path: ['File'], label: FROM_FILES.label, command: FROM_FILES.command }, ...TABLE_MENUS]

/** File ▸ Import… opens the file chooser (this hidden input), followed by the import preview. */
export function TableActions() {
  const editor = useKitEditor()
  const { readOnly, chooseImport } = useTableBar()
  const importInput = useRef<HTMLInputElement>(null)
  const { opens } = editor
  useEffect(() => (readOnly ? undefined : opens('file.import', () => importInput.current?.click())), [opens, readOnly])

  if (readOnly) return null
  return (
    <input
      ref={importInput}
      type="file"
      hidden
      accept={IMPORT_ACCEPT}
      data-testid="table-import-input"
      onChange={(event) => {
        const [file] = event.currentTarget.files ?? []
        event.currentTarget.value = ''
        void chooseImport(file ?? null)
      }}
    />
  )
}

/** The dialogs the bar's actions open; none in a read-only document. */
export function TableBarDialogs() {
  const { source, readOnly, fromFiles, onSelect, libraryOpen, setLibraryOpen, importFile, setImportFile, documentId, fromFilesOpen, setFromFilesOpen } = useTableBar()

  async function addTemplate(template?: TableTemplateDefinition) {
    try {
      const document = await source.documents.get({ documentId: 0 })
      const tableId = await addTemplateToDocument(source, document, template)
      onSelect({ kind: 'table', id: tableId })
      setLibraryOpen(false)
      return true
    } catch {
      return false
    }
  }

  if (readOnly) return null
  return (
    <>
      {fromFiles ? <TableFromFilesDialog open={fromFilesOpen} onOpenChange={setFromFilesOpen} run={fromFiles} onCompleted={(tableId) => onSelect({ kind: 'table', id: tableId })} /> : null}
      {/* Mounted while open, so it opens on the catalog each time. */}
      {libraryOpen ? <TemplateLibraryDialog open onOpenChange={setLibraryOpen} onSelect={addTemplate} /> : null}
      <TableFileImportDialog
        open={Boolean(importFile)}
        file={importFile}
        target={{ kind: 'new_table', documentId }}
        onOpenChange={(open) => {
          if (!open) setImportFile(null)
        }}
        onCompleted={(result: DataImportResult) => {
          if (result.table_id != null) onSelect({ kind: 'table', id: result.table_id })
        }}
      />
    </>
  )
}


/**
 * The start of the records toolbar: with the tables panel hidden, » to show it again and the table
 * shown as a menu of every table and dashboard (to switch without the panel); then Undo and Redo.
 */
export function TableToolbarStart({ history }: { history: ReactNode }) {
  const { t } = useTranslation('table')
  const { tables, dashboards, shown, onSelect, sidebarOpen, toggleSidebar } = useTableBar()
  if (sidebarOpen) return <>{history}</>
  const title = shown?.kind === 'dashboard' ? dashboards.find((item) => item.id === shown.id)?.title : tables.find((item) => shown?.kind === 'table' && item.id === shown.id)?.title
  const ShownIcon = shown?.kind === 'dashboard' ? LayoutDashboard : Sheet
  return (
    <>
      <IconButton icon={ChevronsRight} label={t('sidebar.show')} size="sm" onClick={toggleSidebar} data-testid="table-sidebar-toggle" aria-expanded={false} />
      <MenuButton
        portal
        label={t('sidebar.label')}
        menuTestId="table-switcher-menu"
        trigger={({ open, toggle }) => (
          <button type="button" className="table-kit-switcher" aria-haspopup="menu" aria-expanded={open} onClick={toggle} data-testid="table-switcher">
            <ShownIcon className="table-kit-sidebar-icon" aria-hidden />
            <span className="table-kit-sidebar-name">{title ?? ''}</span>
            <ChevronDown className="table-kit-switcher-chevron" aria-hidden />
          </button>
        )}
      >
        {tables.map((table) => (
          <MenuItem key={`table-${table.id}`} icon={Sheet} label={table.title} checked={shown?.kind === 'table' && shown.id === table.id} onSelect={() => onSelect({ kind: 'table', id: table.id })} testId={`table-switch-${table.id}`} />
        ))}
        {dashboards.map((dashboard) => (
          <MenuItem key={`dashboard-${dashboard.id}`} icon={LayoutDashboard} label={dashboard.title} checked={shown?.kind === 'dashboard' && shown.id === dashboard.id} onSelect={() => onSelect({ kind: 'dashboard', id: dashboard.id })} testId={`dashboard-switch-${dashboard.id}`} />
        ))}
      </MenuButton>
      <span className="data-inline-toolbar-sep" aria-hidden="true" />
      {history}
    </>
  )
}
