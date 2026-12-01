import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { FilesIcon as Files, FileUpIcon as FileUp, LayoutDashboardIcon as LayoutDashboard, PlusIcon as Plus } from '@kition/tessera/icons/react'
import { useTranslation } from 'react-i18next'
import { Button, CommandItem, IconButton, MenuButton, MenuSeparator, fileMenu, useKitEditor } from '@kition/sdk/editor'
import { FileButton, Tabs } from '@kition/tessera/ui'
import type { DataImportResult } from './editor'
import { TableFileImportDialog } from './editor/TableFileImportDialog'
import type { EngineTableDataSource } from './dataSource'
import { addTemplateToDocument } from './templates/addTemplate'
import { TemplateLibraryDialog } from './templates/TemplateLibraryDialog'
import { TableFromFilesDialog, type FromFilesRun } from './TableFromFilesDialog'
import type { TableTemplateDefinition } from './templates/tableTemplates'
import type { Shown } from './shown'

const IMPORT_ACCEPT = '.csv,.tsv,.xlsx,text/csv,text/tab-separated-values,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'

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
}

const TableBarContext = createContext<TableBarState | null>(null)

function useTableBar() {
  const bar = useContext(TableBarContext)
  if (!bar) throw new Error('The tables bar is drawn inside its TableBar.')
  return bar
}

/**
 * The tables bar's state, shared by its two halves in the frame's top bar: the tabs first
 * (`TableTabs`) and the actions before the frame's own (`TableActions`), and by
 * the dialogs they open (`TableBarDialogs`, drawn in the frame's body).
 */
export function TableBar({ children, tables, dashboards, shown, onSelect, source, readOnly, documentPath, fromFiles }: TableBarProps & { children: ReactNode }) {
  const [libraryOpen, setLibraryOpen] = useState(false)
  const [importFile, setImportFile] = useState<File | null>(null)
  const [documentId, setDocumentId] = useState(0)
  const [fromFilesOpen, setFromFilesOpen] = useState(false)
  // A read-only document unmounts the dialog, which stops its run; it does not open again by itself.
  useEffect(() => {
    if (readOnly) setFromFilesOpen(false)
  }, [readOnly])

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
    }),
    [tables, dashboards, shown, onSelect, source, readOnly, documentPath, fromFiles, libraryOpen, importFile, documentId, fromFilesOpen],
  )
  return <TableBarContext.Provider value={value}>{children}</TableBarContext.Provider>
}

/**
 * The document's tables and dashboards, the one shown highlighted: Tessera's tab row as
 * navigation, each a button in the Tab order, the one shown aria-current="page".
 */
export function TableTabs() {
  const { t } = useTranslation('table')
  const { tables, dashboards, shown, onSelect } = useTableBar()
  const activeKey = shown ? `${shown.kind}-${shown.id}` : undefined
  // The tables, then the dashboards; a key names the kind and the id.
  const items = [
    ...tables.map((table) => ({
      key: `table-${table.id}`,
      label: table.title,
      title: table.title,
      testId: `table-tab-${table.id}`,
    })),
    ...dashboards.map((dashboard) => ({
      key: `dashboard-${dashboard.id}`,
      text: dashboard.title,
      title: dashboard.title,
      label: (
        <>
          <LayoutDashboard className="size-3.5 shrink-0" aria-hidden />
          <span>{dashboard.title}</span>
        </>
      ),
      testId: `dashboard-tab-${dashboard.id}`,
    })),
  ]

  return (
    <Tabs
      navigation
      size="2xs"
      label={t('kit.tables')}
      testId="table-tabs"
      className="table-kit-tab-strip"
      items={items}
      activeKey={activeKey}
      onChange={(key) => {
        const at = key.indexOf('-')
        const kind = key.slice(0, at)
        const id = key.slice(at + 1)
        onSelect(kind === 'table' ? { kind: 'table', id: Number(id) } : { kind: 'dashboard', id })
      }}
    />
  )
}

/**
 * The bar's actions: the File menu (KitCommon CM-S1: Import…, Export…, Properties…, the SDK's rows
 * and labels; the frame draws Export… as the top bar's export button too), and, unless the document
 * is read-only, adding a table (blank or from a template), importing a file as a new table, and
 * making a table from files (one record a file, `fromFiles`). File ▸ Import… (`file.import` run
 * without parameters) opens the same file chooser as the import button, then the import's preview.
 */
export function TableActions() {
  const { t } = useTranslation('table')
  const editor = useKitEditor()
  const { readOnly, fromFiles, setLibraryOpen, chooseImport, setFromFilesOpen } = useTableBar()
  const importInput = useRef<HTMLInputElement>(null)
  const { opens } = editor
  useEffect(() => (readOnly ? undefined : opens('file.import', () => importInput.current?.click())), [opens, readOnly])
  const { byId, host, t: shared } = editor
  const fileRows = useMemo(() => fileMenu({ byId, host, t: shared }), [byId, host, shared])

  return (
    <span className="table-kit-tab-actions" data-testid="table-actions">
      {fileRows.length ? (
        <MenuButton
          label={shared('commonFile')}
          menuTestId="table-file-menu"
          trigger={({ open, toggle }) => (
            <Button variant="ghost" size="xs" aria-haspopup="menu" aria-expanded={open} onClick={toggle} data-kit-ui-id="menu:File" data-testid="table-file">
              {shared('commonFile')}
            </Button>
          )}
        >
          {fileRows.map((row, index) =>
            row.command === '---' ? <MenuSeparator key={`separator-${index}`} /> : <CommandItem key={row.command} command={row.command} label={row.label} shortcut={row.shortcut ?? null} path={row.path} />,
          )}
        </MenuButton>
      ) : null}
      {readOnly ? null : (
        <>
          <IconButton icon={Plus} label={t('kit.addTable')} size="xs" onClick={() => setLibraryOpen(true)} data-testid="table-add" />
          {/* Opens the file chooser (Tessera's FileButton, its hidden input beside it). */}
          <FileButton
            iconOnly
            variant="ghost"
            size="xs"
            aria-label={t('kit.importTable')}
            title={t('kit.importTable')}
            accept={IMPORT_ACCEPT}
            onFiles={([file]) => void chooseImport(file ?? null)}
            inputTestId="table-import-input"
            inputRef={importInput}
            data-testid="table-import"
          >
            <FileUp size={16} aria-hidden />
          </FileButton>
          {fromFiles ? <IconButton icon={Files} label={t('kit.fromFiles.title')} size="xs" onClick={() => setFromFilesOpen(true)} data-testid="table-from-files" /> : null}
        </>
      )}
    </span>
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
