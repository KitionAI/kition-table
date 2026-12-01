import { useEffect, useMemo, useRef, useState } from 'react'
import { I18nextProvider } from 'react-i18next'
import type { i18n } from 'i18next'
import { StringsProvider } from '@kition/tessera/ui'
import { ConfirmProvider, EditorFrame, ICON_STROKE, KitEditorProvider, TesseraIcons, createKitStrings, listCheckpoints, readCheckpoint, useKitEditor, useKitEditorState, useKitSession, type HostConnection } from '@kition/sdk/editor'
import { TableDataSourceProvider, TableHostProvider } from './editor'
import { TableEditor } from './editor/TableEditor'
import { DashboardEditor } from './editor/DashboardEditor'
import { createWorkerTableDataSource, toBase64 } from './dataSource'
import { describe, engineManifest } from './engine'
import { hostServices } from './hostRequests'
import { engineAIRun } from './aiFields'
import { tableFromFiles, type FromFilesTitles } from './fromFiles'
import type { FromFilesRun } from './TableFromFilesDialog'
import { CATALOGS } from './strings'
import { aiUnavailable, kitTableHost, type HostMessages } from './tableHost'
import { exportTableThroughHost, type TableExportFormat } from './exportFile'
import { TableActions, TableBar, TableBarDialogs, TableTabs } from './TableTabs'
import { resolveShown, shownOfView, type Shown } from './shown'

/** Undo and Redo keys belong to the table editor, which applies what they change; the shell's buttons still run them. */
const editorKeys = (command: string) => command === 'edit.undo' || command === 'edit.redo'

/**
 * The frame has no command tabs: the table editor draws its own toolbar, and the frame's top bar
 * lists the document's tables and dashboards after its name, with the bar's actions at its end.
 */
const NO_TABS = [] as const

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
  const manifest = useMemo(engineManifest, [])
  const session = useKitSession(host, manifest, describe)
  const editor = useKitEditorState(session, host, t, 'table')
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
          kept: host.replica,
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
      ),
    [path, fontListeners, host],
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
  // Export: the engine answers the file's bytes, the host writes them as a new file.
  const exportTable = useMemo(
    () => (format: TableExportFormat, table: { id: number; title: string }) =>
      exportTableThroughHost(
        async (command, params) => {
          const answer = await latest.current.run(command, params, null, { refresh: 'none' })
          if (answer == null) throw new Error('The table is not open.')
          return answer
        },
        host,
        format,
        table,
        latest.current.state?.tables?.length ?? 1,
      ),
    [host],
  )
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
    () => kitTableHost(host.init.locale, source, hostServices(host), messages, exportTable),
    [host, messages, source, exportTable],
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
  const tables = session.state?.tables ?? []
  const dashboards = session.state?.dashboards ?? []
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
              <TableBar tables={tables} dashboards={dashboards} shown={shown} onSelect={setChosen} source={source} readOnly={readOnly} documentPath={path} fromFiles={fromFiles}>
              {/* The tables and dashboards are in the frame's top bar, after the name, and the bar's
                  actions before the frame's own: Focus, which replaces the top bar, shows the table alone. */}
              <EditorFrame
                tabs={NO_TABS}
                title={
                  <div className="table-kit-top">
                    <span className="table-kit-title" data-testid="table-title" title={host.init.document.name}>
                      {host.init.document.name}
                    </span>
                    {session.doc ? <TableTabs /> : null}
                  </div>
                }
                actions={session.doc ? <TableActions /> : null}
                hiddenCommands={editorKeys}
                // The editor draws its own footer (the record count): the frame draws no status bar under it.
                statusBar={false}
              >
                {/* The bar's dialogs, in the body: entering Focus does not close them. */}
                {session.doc ? <TableBarDialogs /> : null}
                <div className="table-kit-body" data-testid="table-body">
                  {session.doc && shown?.kind === 'dashboard' ? (
                    <DashboardEditor key={shown.id} dashboardId={shown.id} documentPath={path} topbarEnd={<DocumentState />} />
                  ) : session.doc ? (
                    <TableEditor documentPath={path} markerContent="" pinnedTableId={shown?.kind === 'table' ? shown.id : undefined} readOnly={readOnly} footerEnd={<DocumentState />} />
                  ) : session.failure ? (
                    <div className="kui-message" data-testid="table-failed">
                      {t('openFailed')}: {session.failure}
                    </div>
                  ) : (
                    <div className="kui-message kui-muted">{t('opening')}</div>
                  )}
                </div>
              </EditorFrame>
              </TableBar>
            </KitEditorProvider>
          </TableHostProvider>
        </TableDataSourceProvider>
      </ConfirmProvider>
      </StringsProvider>
    </I18nextProvider>
  )
}

/**
 * What the frame's status bar shows of the document (unsaved, edited by the agent or by the app),
 * in the editor's own footer: the frame draws no status bar under it.
 */
function DocumentState() {
  const { session, t, testId } = useKitEditor()
  return (
    <>
      {session.dirty ? <span data-testid={`${testId}-unsaved`}>{t('unsaved')}</span> : null}
      {session.editedBy?.by === 'agent' ? (
        <span className="kui-agent-edited" data-testid={`${testId}-agent-edited`}>
          <TesseraIcons.SparklesIcon size={12} strokeWidth={ICON_STROKE} aria-hidden="true" />
          {t('agentEdited')}
        </span>
      ) : session.editedBy?.by === 'system' ? (
        // The host's own change (Kit UI protocol 2.7): the app, named by its feature on hover.
        <span className="kui-host-edited" data-testid={`${testId}-host-edited`} title={session.editedBy.originLabel}>
          {t('hostEdited')}
        </span>
      ) : null}
    </>
  )
}
