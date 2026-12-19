import { TableCollaboration, agentLeaseScope, installTableLeases } from './collaboration'
import { useEffect, useMemo, useRef, useState } from 'react'
import { I18nextProvider } from 'react-i18next'
import type { i18n } from 'i18next'
import { StringsProvider } from '@kition/tessera/ui'
import { ConfirmProvider, EditorFrame, HistoryButtons, KitEditorProvider, createKitStrings, listCheckpoints, readCheckpoint, useKitEditorState, useKitSession, type CommentsOptions, type ExportOptions, type HostConnection } from '@kition/sdk/editor'
import { TableDataSourceProvider, TableEditorCommandsProvider, TableHostProvider, useTableEditorCommandsStore } from './editor'
import { TableEditor } from './editor/TableEditor'
import { DashboardEditor } from './editor/DashboardEditor'
import { createWorkerTableDataSource, toBase64 } from './dataSource'
import { describe, engineManifest, outlineInfo, type TableInfo } from './engine'
import { hostServices } from './hostRequests'
import { engineAIRun } from './aiFields'
import { tableFromFiles, type FromFilesTitles } from './fromFiles'
import type { FromFilesRun } from './TableFromFilesDialog'
import { CATALOGS } from './strings'
import { aiUnavailable, kitTableHost, type HostMessages } from './tableHost'
import { exportBaseName, exportsSeveralFiles, exportTables, type TableExportFormat } from './exportFile'
import manifest from '../../kit.json'
import { TableActions, TableBar, TableBarDialogs, TableMenus, TableSidebar, TableToolbarStart } from './TableTabs'
import { tablePhrases } from './menus'
import { resolveShown, shownOfView, type Shown } from './shown'
import { CommentBridge, CommentBridgeContext, type CommentIds } from './editor/table/lib/commentBridge'

/** Undo and Redo keys belong to the table editor, which applies what they change; the shell's buttons still run them. */
const editorKeys = (command: string) => command === 'edit.undo' || command === 'edit.redo'
/** An agent's step takes the leases the person's edit takes (Kit UI protocol 7b). */
const SESSION = { agentLeaseScope } as const

/**
 * How many of the newest checkpoints a record's history reads (the engine reads as many,
 * `STORED_HISTORY_POINTS` in crates/engine/file/src/kdm/changes.rs): each is the whole document's
 * snapshot, read from the host and loaded by the engine.
 */
const STORED_HISTORY_POINTS = 10

/** The theme's `.dark` class follows the host's color scheme (@kition/sdk/editor sets `data-color-scheme`). */
function useDarkClass() {
  useEffect(() => {
    const root = document.documentElement
    const apply = () => root.classList.toggle('dark', root.dataset.colorScheme === 'dark')
    apply()
    const observer = new MutationObserver(apply)
    observer.observe(root, { attributes: true, attributeFilter: ['data-color-scheme'] })
    return () => observer.disconnect()
  }, [])
}

export function App({ host, i18n }: { host: HostConnection; i18n: i18n }) {
  useDarkClass()
  const t = useMemo(() => createKitStrings(CATALOGS, host.init.locale), [host])
  const engine = useMemo(engineManifest, [])
  useEffect(() => installTableLeases(host), [host])
  const session = useKitSession(host, engine, describe, SESSION)
  // The menus' English labels in the editor's language (their rows and the engine's Undo and Redo).
  const phrase = useMemo(() => tablePhrases(i18n.getFixedT(null, 'table')), [i18n])
  const editor = useKitEditorState(session, host, t, 'table', phrase)
  // The table editor shown publishes what the frame's menus run on it.
  const commands = useTableEditorCommandsStore()
  const path = host.init.document.path
  const readOnly = host.readOnly === true || session.state?.readOnly != null

  // The data source reads the session through a ref, so the editor keeps one source.
  const latest = useRef(session)
  latest.current = session
  // The engine's lazy fonts, followed across the engines the session opens.
  const fontListeners = useMemo(() => new Set<() => void>(), [])
  useEffect(() => session.doc?.onFonts(() => fontListeners.forEach((listener) => listener())), [session.doc, fontListeners])
  const source = useMemo(
    () =>
      createWorkerTableDataSource(
        {
          collaboration: new TableCollaboration(host, async params => {
            const raw = await latest.current.doc?.invoke<string>('collaborationIds', JSON.stringify(params))
            if (!raw) throw new Error('The table is not open.')
            return JSON.parse(raw)
          }),
          run: (command, params, refresh) => latest.current.run(command, params, null, { refresh }),
          invoke: async <T,>(method: string, ...args: unknown[]) => {
            const open = latest.current.doc
            if (!open) throw new Error('The table is not open.')
            return open.invoke<T>(method, ...args)
          },
          revision: () => latest.current.doc?.info.revision ?? 0,
          fonts: {
            pending: () => (latest.current.doc?.fontsPending ?? 0) > 0,
            subscribe: (listener) => {
              fontListeners.add(listener)
              return () => fontListeners.delete(listener)
            },
            loadAll: async () => latest.current.doc?.loadFonts(),
          },
        },
        path,
        {
          kept: host.kdmState,
          checkpoints: async () => {
            // The newest checkpoints with the snapshots the host keeps for them: the history
            // before this session is what differs between consecutive ones.
            // Read one at a time, newest first: one snapshot is held as bytes while it is encoded.
            const listed = await listCheckpoints(host.files, path, { limit: STORED_HISTORY_POINTS })
            if (!listed) return null
            const read: Array<{ version: string; time: number; author?: string; snapshot: string }> = []
            for (const { id, version, time, author } of listed.checkpoints) {
              const kept = await readCheckpoint(host.files, path, id).catch(() => null)
              if (kept) read.push({ version, time, ...(author ? { author } : {}), snapshot: toBase64(new Uint8Array(kept.snapshot)) })
            }
            return read.reverse()
          },
        },
        // Attachments are assets the host keeps; a host that keeps none refuses them with this notice.
        { host, unavailable: i18n.getFixedT(null, 'table')('kit.attachmentsUnavailable') },
      ),
    [path, fontListeners, host, i18n],
  )
  // The document opened again from its file (the file changed on disk, Load the new version) is
  // a new engine: the editor reads it again.
  const doc = session.doc
  const opened = useRef(doc)
  useEffect(() => {
    if (!doc) return
    if (opened.current && opened.current !== doc) source.reopened(doc.info.revision)
    opened.current = doc
  }, [doc, source])
  const revision = session.doc?.info.revision
  useEffect(() => {
    if (revision != null) source.observe(revision)
  }, [source, revision])
  // The tables and dashboards the shell shows, by the editor's ids (`file.outline`), read again
  // whenever the document changes.
  const [outline, setOutline] = useState<Pick<TableInfo, 'tables' | 'dashboards'>>({ tables: [], dashboards: [] })
  useEffect(() => {
    if (revision == null || !doc) return
    let live = true
    latest.current
      .run('file.outline', {}, null, { refresh: 'none' })
      .then((answer) => {
        if (live && answer != null) setOutline(outlineInfo(answer))
      })
      .catch(() => undefined)
    return () => {
      live = false
    }
  }, [doc, revision])
  // The host's messages, in the person's language.
  const messages = useMemo<HostMessages>(() => {
    const strings = i18n.getFixedT(null, 'table')
    return {
      designFailed: strings('kit.designFailed'),
      workflowFailed: strings('kit.workflowFailed'),
      aiUnavailable: strings('kit.aiUnavailable'),
      aiSetUp: strings('kit.aiSetUp'),
      settingsFailed: strings('kit.settingsFailed'),
    }
  }, [i18n])
  const tableHost = useMemo(
    () => ({
      ...kitTableHost(host.init.locale, source, hostServices(host), messages),
      canDownload: host.permissions.download,
    }),
    [host, messages, source],
  )

  // A table from files: the engine's commands, and the host's model for the design and the AI
  // fields; the titles of what it makes are the person's language's, and a host without a model
  // set up gets the AI controls' own notice.
  const fromFiles = useMemo<FromFilesRun>(() => {
    const services = hostServices(host)
    const unavailable = aiUnavailable(services, messages)
    const titles = i18n.getFixedT(null, 'table')('kit.fromFiles.defaults', { returnObjects: true }) as FromFilesTitles
    return (files, request, options) =>
      tableFromFiles({ source, services, runField: engineAIRun(source, services, unavailable), files, request, titles, onUnavailable: unavailable, ...options })
  }, [host, i18n, messages, source])

  // The table or dashboard shown: the one chosen (first the host's `document.view`, then each
  // `document/reveal` and tab), while the document has it, or its first table.
  const { tables, dashboards } = outline
  const [chosen, setChosen] = useState<Shown | null>(() => shownOfView(host.view))
  useEffect(
    () =>
      host.onReveal((view) => {
        const named = shownOfView(view)
        if (named) setChosen(named)
      }),
    [host],
  )
  const shown = resolveShown(chosen, tables, dashboards)

  // Comments (KitCommon CM-C): the table's own threads, on records and fields
  // (`editor/table/lib/commentBridge.ts`). The grid shown gives the selection's anchor and shows a
  // thread's place chosen in the panel, after showing its table; pressing a mark shows its thread
  // beside its cells (`markers: 'kit'`). A commenter deletes only their own comments.
  const bridge = useMemo(
    () =>
      new CommentBridge(async (query) => {
        const raw = await latest.current.doc?.invoke<string>('collaborationIds', JSON.stringify(query))
        if (!raw) throw new Error('The table is not open.')
        return JSON.parse(raw) as CommentIds
      }),
    [],
  )
  bridge.showTable = (tableId) => setChosen({ kind: 'table', id: tableId })
  const me = host.init.document.comments?.me ?? null
  const commenter = host.readOnly === true && host.init.document.comments?.canComment === true
  const commentOptions = useMemo<CommentsOptions>(
    () => ({
      markers: 'kit',
      markerVariant: () => 'cell',
      selectionAnchor: () => bridge.anchor(),
      onActivate: (thread) => void bridge.reveal({ ...thread.anchor, ids: [...(thread.anchor.ids ?? [])] }).catch(() => undefined),
      canDelete: (comment) => !commenter || (me !== null && comment.author === me),
    }),
    [bridge, commenter, me],
  )

  // Export (KitCommon CM-F): the frame's export dialog (File ▸ Export…, Mod+Shift+E) with the formats of kit.json `exports`, for the table shown or every
  // table; the engine answers each table's file (`file.export`), named after the document (and the
  // table, in a document of several), and the frame writes the files beside the document through
  // the host and says what it wrote.
  const shownTable = shown?.kind === 'table' ? tables.find((table) => table.id === shown.id) : undefined
  const exportOptions = useMemo<ExportOptions>(() => {
    const strings = i18n.getFixedT(null, 'table')
    const run = async (command: string, params: Record<string, unknown>) => {
      const answer = await latest.current.run(command, params, null, { refresh: 'none' })
      if (answer == null) throw new Error('The table is not open.')
      return answer
    }
    return {
      scopes: [
        { id: 'table', label: strings('kit.exportThisTable'), disabled: !shownTable, params: () => ({ tableId: shownTable?.id }) },
        { id: 'all', label: strings('kit.exportAllTables'), disabled: Boolean(shownTable) && tables.length < 2 },
      ],
      defaultScope: shownTable ? 'table' : 'all',
      baseName: (_, scope) => exportBaseName(host.init.document.path, host.init.document.name, scope === 'table' && tables.length > 1 ? shownTable?.title : null),
      // All tables of several writes one file a table: Choose… asks the host for a folder.
      multipleFiles: (_, scope) => exportsSeveralFiles(scope, tables.length),
      // The table comes from the scope, not from a field.
      fields: { tableId: null },
      run: (params, { signal }) => {
        const chosen = 'tableId' in params ? tables.filter((table) => table.id === params.tableId) : tables
        return exportTables(run, host.init.document, params.format as TableExportFormat, chosen, tables.length, signal)
      },
    }
  }, [host, i18n, shownTable, tables])
  // The frame's status bar holds the editor's footer (the record count, sums, the selection), before
  // the document's state the frame shows (unsaved, edited by the agent).
  const [statusSlot, setStatusSlot] = useState<HTMLSpanElement | null>(null)

  return (
    <I18nextProvider i18n={i18n}>
      {/* The editor's providers wrap the shell too: the bar's tabs import and add tables. The
          confirm dialog draws outside the frame's strings: it takes the shell's (Tessera's keys
          in the host's language) here. */}
      <StringsProvider strings={t} locale={host.init.locale}>
      <ConfirmProvider>
        <TableDataSourceProvider value={source}>
          <TableHostProvider value={tableHost}>
            <KitEditorProvider editor={editor}>
            <CommentBridgeContext.Provider value={bridge}>
              <TableBar tables={tables} dashboards={dashboards} shown={shown} onSelect={setChosen} source={source} readOnly={readOnly} documentPath={path} fromFiles={fromFiles} commands={commands}>
              {/* The frame's top bar is every kit's: the menus on the left (File, Edit, Insert, View),
                  the frame's own at its right end (the host's tab names the document). The tables and
                  dashboards are a sidebar on the left; Undo and Redo lead the editor's toolbar. */}
              <TableMenus>
              {(tabs) => (
              <EditorFrame
                tabs={tabs}
                barHistory={false}
                autosave
                ownKeys={manifest.ui.keys}
                actions={session.doc ? <TableActions /> : null}
                sidebar={session.doc ? <TableSidebar /> : null}
                hiddenCommands={editorKeys}
                exportOptions={exportOptions}
                commentOptions={commentOptions}
                status={<span ref={setStatusSlot} className="table-kit-status" data-testid="table-status" />}
              >
                {/* The bar's dialogs, in the body. */}
                {session.doc ? <TableBarDialogs /> : null}
                <div className="table-kit-body" data-testid="table-body">
                  {session.doc && shown?.kind === 'dashboard' ? (
                    <DashboardEditor readOnly={readOnly} key={shown.id} dashboardId={shown.id} documentPath={path} />
                  ) : session.doc ? (
                    <TableEditorCommandsProvider store={commands}>
                      <TableEditor documentPath={path} markerContent="" pinnedTableId={shown?.kind === 'table' ? shown.id : undefined} readOnly={readOnly} statusSlot={statusSlot} toolbarStart={<TableToolbarStart history={<HistoryButtons />} />} />
                    </TableEditorCommandsProvider>
                  ) : session.failure ? (
                    <div className="kui-message" data-testid="table-failed">
                      {t('openFailed')}: {session.failure}
                    </div>
                  ) : (
                    <div className="kui-message kui-muted">{t('opening')}</div>
                  )}
                </div>
              </EditorFrame>
              )}
              </TableMenus>
              </TableBar>
            </CommentBridgeContext.Provider>
            </KitEditorProvider>
          </TableHostProvider>
        </TableDataSourceProvider>
      </ConfirmProvider>
      </StringsProvider>
    </I18nextProvider>
  )
}
