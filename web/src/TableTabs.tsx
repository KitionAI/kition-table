import { useEffect, useState } from 'react'
import { DownloadIcon as Download, FilesIcon as Files, FileUpIcon as FileUp, LayoutDashboardIcon as LayoutDashboard, PlusIcon as Plus } from '@kition/tessera/icons/react'
import { useTranslation } from 'react-i18next'
import { IconButton, MenuButton, MenuItem } from '@kition/sdk/editor'
import { FileButton, Tabs } from '@kition/tessera/ui'
import { DATA_TABLE_ACTION_EVENT, type DataImportResult, type TableAction, type TableActionEventDetail } from './editor'
import { TableFileImportDialog } from './editor/TableFileImportDialog'
import type { EngineTableDataSource } from './dataSource'
import { addTemplateToDocument } from './templates/addTemplate'
import { TemplateLibraryDialog } from './templates/TemplateLibraryDialog'
import { TableFromFilesDialog, type FromFilesRun } from './TableFromFilesDialog'
import type { TableTemplateDefinition } from './templates/tableTemplates'
import type { Shown } from './shown'

const IMPORT_ACCEPT = '.csv,.tsv,.xlsx,text/csv,text/tab-separated-values,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'

/**
 * The document's tables and dashboards in the bar, the one shown highlighted; exporting the table
 * shown (CSV, Markdown: the table editor writes it beside the document through the host); and,
 * unless the document is read-only, adding a table (blank or from a template), importing a file
 * as a new table, and making a table from files (one record a file, `fromFiles`).
 */
export function TableTabs({
  tables,
  dashboards,
  shown,
  onSelect,
  source,
  readOnly,
  documentPath,
  fromFiles,
}: {
  tables: Array<{ id: number; title: string }>
  dashboards: Array<{ id: string; title: string }>
  shown: Shown | null
  onSelect: (shown: Shown) => void
  source: EngineTableDataSource
  readOnly: boolean
  documentPath: string
  /** Makes a table from files; the bar offers it when given. */
  fromFiles?: FromFilesRun
}) {
  const { t } = useTranslation('table')
  const [libraryOpen, setLibraryOpen] = useState(false)
  const [importFile, setImportFile] = useState<File | null>(null)
  const [documentId, setDocumentId] = useState(0)
  const [fromFilesOpen, setFromFilesOpen] = useState(false)
  // A read-only document unmounts the dialog, which stops its run; it does not open again by itself.
  useEffect(() => {
    if (readOnly) setFromFilesOpen(false)
  }, [readOnly])

  /** Asks the table editor showing the table to export it. */
  function exportShown(action: TableAction) {
    window.dispatchEvent(new CustomEvent<TableActionEventDetail>(DATA_TABLE_ACTION_EVENT, { detail: { documentPath, action } }))
  }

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

  async function chooseImport(file: File | null) {
    if (!file) return
    setDocumentId((await source.documents.get({ documentId: 0 })).id)
    setImportFile(file)
  }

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
    <>
      {/* Tessera's tab row as navigation: each table and dashboard a button in the Tab order, the one
          shown aria-current="page"; the bar's actions at its end. */}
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
        extra={
          <span className="table-kit-tab-actions">
            {shown?.kind === 'table' ? (
              <MenuButton
                trigger={({ open, toggle }) => (
                  <IconButton
                    icon={Download}
                    label={t('kit.export')}
                    size="xs"
                    aria-haspopup="menu"
                    aria-expanded={open}
                    onClick={toggle}
                    data-testid="table-export"
                  />
                )}
              >
                <MenuItem label={t('kit.exportCsv')} onSelect={() => exportShown('export_csv')} testId="table-export-csv" />
                <MenuItem label={t('kit.exportMarkdown')} onSelect={() => exportShown('export_markdown')} testId="table-export-md" />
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
                  data-testid="table-import"
                >
                  <FileUp size={16} aria-hidden />
                </FileButton>
                {fromFiles ? (
                  <IconButton icon={Files} label={t('kit.fromFiles.title')} size="xs" onClick={() => setFromFilesOpen(true)} data-testid="table-from-files" />
                ) : null}
              </>
            )}
          </span>
        }
      />
      {readOnly ? null : (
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
      )}
    </>
  )
}
