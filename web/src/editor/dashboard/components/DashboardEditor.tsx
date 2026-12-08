import 'react-grid-layout/css/styles.css'
import 'react-resizable/css/styles.css'

import { LayoutDashboardIcon as LayoutDashboard, LockIcon as Lock, RefreshCwIcon as RefreshCw, LockOpenIcon as Unlock } from '@kition/tessera/icons/react'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import {
  Responsive,
  WidthProvider,
  type Layout,
  type ResponsiveLayouts,
} from 'react-grid-layout/legacy'

import { RecordSurface } from '../../../RecordCollaboration'
import { DashboardWidgetCard } from './DashboardWidgetCard'
import { executeDashboardWidgetQuery } from '../lib/dashboardQuery'
import { useTableDataSource } from '../../table/ports/TableDataSource'
import { useTableLiveChanges } from '../../table/ports/useTableLiveChanges'
import type {
  DashboardLayoutItem,
  DataDashboard,
  DataDocument,
  DataRecord,
  DataTable,
} from '../../types/dataDocument'
import { Button } from '@kition/sdk/editor'

const ResponsiveDashboardGrid = WidthProvider(Responsive)
type DashboardBreakpoint = 'lg' | 'md' | 'sm' | 'xs' | 'xxs'
/** A drag or resize fires its own stop event; debounced so a quick run of them (or a drag
 * immediately followed by a resize) saves once instead of once per gesture. */
const LAYOUT_SAVE_DEBOUNCE_MS = 300

/** A dashboard of a table document, on the data source its root provides (`TableDataSourceProvider`). */
export function DashboardEditor({
  readOnly = false,
  dashboardId,
  documentPath,
  topbarEnd,
}: {
  readOnly?: boolean
  dashboardId: string
  documentPath: string
  /** Drawn in the top bar before its buttons: the host's document state (unsaved, edited by the agent) when it draws no status bar. */
  topbarEnd?: ReactNode
}) {
  const dataSource = useTableDataSource()
  const [dashboard, setDashboard] = useState<DataDashboard | null>(null)
  const [document, setDocument] = useState<DataDocument | null>(null)
  const [records, setRecords] = useState<DataRecord[]>([])
  const [sourceTable, setSourceTable] = useState<DataTable | null>(null)
  const [editing, setEditing] = useState(false)
  const [breakpoint, setBreakpoint] = useState<DashboardBreakpoint>('lg')
  const [phase, setPhase] = useState<'loading' | 'ready' | 'error'>('loading')
  const [error, setError] = useState('')
  const [savingLayout, setSavingLayout] = useState(false)
  const { t } = useTranslation('table')

  const load = useCallback(async () => {
    setPhase('loading')
    setError('')
    try {
      const openedDocument = await dataSource.documents.open({ path: documentPath })
      const listed = await dataSource.dashboards.list({ documentId: openedDocument.id })
      const openedDashboard = (listed.items || []).find((item) => item.id === dashboardId)
      if (!openedDashboard) {
        throw new Error(t('dashboard.notFound'))
      }
      const table = openedDocument.tables?.find(
        (item) => item.id === openedDashboard.sourceTableId,
      ) || null
      if (!table) throw new Error(t('dashboard.sourceNotFound'))
      const result = await dataSource.records.list({ documentId: openedDocument.id, tableId: table.id, limit: 500, offset: 0 })
      setDocument(openedDocument)
      setDashboard(openedDashboard)
      setSourceTable(table)
      setRecords(result.items || [])
      setPhase('ready')
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : t('dashboard.loadFailed'))
      setPhase('error')
    }
  }, [dataSource, dashboardId, documentPath, t])

  useEffect(() => {
    void load()
  }, [load])

  useEffect(() => {
    function handleRecordChange(event: Event) {
      const detail = (event as CustomEvent<{
        vaultPath?: string
        tableId?: number
      }>).detail
      if (detail?.vaultPath !== documentPath || detail.tableId !== sourceTable?.id) return
      void load()
    }
    window.addEventListener('kition:data-document:record:upsert', handleRecordChange)
    window.addEventListener('kition:data-document:record:delete', handleRecordChange)
    return () => {
      window.removeEventListener('kition:data-document:record:upsert', handleRecordChange)
      window.removeEventListener('kition:data-document:record:delete', handleRecordChange)
    }
  }, [documentPath, load, sourceTable?.id])

  // Another window edited this dashboard (its config, or another of the document's dashboards
  // whose widgets this one doesn't share) — reload to pick it up.
  useTableLiveChanges(document?.id ?? null, {
    onDashboards: () => void load(),
  })

  const layoutSaveTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(() => () => {
    if (layoutSaveTimer.current) clearTimeout(layoutSaveTimer.current)
  }, [])

  const widgetResults = useMemo(() => {
    const results = new Map<string, ReturnType<typeof executeDashboardWidgetQuery>>()
    if (!dashboard || !sourceTable) return results
    const labels = { empty: t('dashboard.empty'), attachment: t('dashboard.attachment') }
    dashboard.widgets.forEach((widget) => {
      results.set(widget.id, executeDashboardWidgetQuery(widget, records, sourceTable.fields || [], labels))
    })
    return results
  }, [dashboard, records, sourceTable, t])

  const layouts = useMemo<ResponsiveLayouts<DashboardBreakpoint>>(() => {
    const desktop = toGridLayout(dashboard?.layout || [])
    const compact = toSingleColumnLayout(dashboard?.layout || [])
    return { lg: desktop, md: desktop, sm: desktop, xs: compact, xxs: compact }
  }, [dashboard?.layout])

  const smallScreen = breakpoint === 'xs' || breakpoint === 'xxs'
  const layoutEditing = !readOnly && editing && !smallScreen

  const persistLayout = useCallback((layout: Layout) => {
    if (readOnly || !dashboard || !document || smallScreen) return
    const nextDashboard: DataDashboard = {
      ...dashboard,
      layout: layout.map((item) => ({
        widgetId: item.i,
        x: item.x,
        y: item.y,
        width: item.w,
        height: item.h,
        ...(item.minW != null ? { minWidth: item.minW } : {}),
        ...(item.minH != null ? { minHeight: item.minH } : {}),
      })),
    }
    setDashboard(nextDashboard)
    setSavingLayout(true)
    if (layoutSaveTimer.current) clearTimeout(layoutSaveTimer.current)
    layoutSaveTimer.current = setTimeout(() => {
      void dataSource.dashboards.upsert({ documentId: document.id, dashboardId: nextDashboard.id, ...nextDashboard })
        .then((updated) => {
          setDocument(document)
          setDashboard(updated)
        })
        .catch((saveError) => {
          setError(saveError instanceof Error ? saveError.message : t('dashboard.layoutSaveFailed'))
        })
        .finally(() => setSavingLayout(false))
    }, LAYOUT_SAVE_DEBOUNCE_MS)
  }, [dashboard, dataSource, document, readOnly, smallScreen])

  if (phase === 'loading') {
    return (
      <div className="flex h-full items-center justify-center bg-muted/30" role="status">
        <span className="workspace-pane-spinner" aria-hidden="true" />
        <span className="sr-only">{t('dashboard.loading')}</span>
      </div>
    )
  }

  if (phase === 'error' || !dashboard || !sourceTable) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4 bg-muted/30 p-8 text-center">
        <LayoutDashboard className="size-9 text-muted-foreground" />
        <div>
          <h1 className="text-base font-semibold text-foreground">{t('dashboard.unavailable')}</h1>
          <p className="mt-1 max-w-md text-sm text-muted-foreground">{error || t('dashboard.notFound')}</p>
        </div>
        <Button variant="secondary" size="sm" onClick={() => void load()}>
          <RefreshCw />
          {t('dashboard.tryAgain')}
        </Button>
      </div>
    )
  }

  return (
    <RecordSurface tableId={sourceTable.id} dashboardId={dashboard.id}><div className="flex h-full min-h-0 flex-col bg-muted/30" data-testid="dashboard-editor-pane">
      <header className="dashboard-editor-topbar flex min-h-14 shrink-0 items-center gap-3 border-b border-border bg-background px-5 py-3">
        <div className="dashboard-editor-topbar__icon flex size-8 items-center justify-center rounded-lg bg-primary/10 text-primary">
          <LayoutDashboard className="size-4" />
        </div>
        <div className="min-w-0 flex-1">
          <h1 className="dashboard-editor-topbar__title truncate text-base font-semibold text-foreground">{dashboard.title}</h1>
          <p className="truncate text-xs text-muted-foreground">
            {t('dashboard.liveFrom', { table: sourceTable.title, records: t('footer.recordsCount', { count: records.length }) })}
          </p>
        </div>
        {savingLayout ? <span className="text-xs text-muted-foreground">{t('dashboard.savingLayout')}</span> : null}
        {topbarEnd ? <span className="flex items-center gap-2 text-xs text-muted-foreground">{topbarEnd}</span> : null}
        <Button variant="secondary" size="sm" onClick={() => void load()}>
          <RefreshCw />
          {t('dashboard.refresh')}
        </Button>
        {!readOnly && <Button
          variant={layoutEditing ? 'primary' : 'secondary'}
          size="sm"
          disabled={smallScreen}
          title={smallScreen ? t('dashboard.layoutNeedsWidth') : undefined}
          onClick={() => setEditing((current) => !current)}
        >
          {layoutEditing ? <Unlock /> : <Lock />}
          {layoutEditing ? t('dashboard.finishLayout') : t('dashboard.customizeLayout')}
        </Button>}
      </header>
      {error ? (
        <div className="border-b border-destructive-border bg-destructive-background px-5 py-2 text-xs text-destructive-strong">
          {error}
        </div>
      ) : null}
      <div className="min-h-0 flex-1 overflow-auto">
        <ResponsiveDashboardGrid
          className="dashboard-grid"
          layouts={layouts}
          breakpoints={{ lg: 1200, md: 996, sm: 768, xs: 480, xxs: 0 }}
          cols={{ lg: 12, md: 12, sm: 12, xs: 1, xxs: 1 }}
          rowHeight={80}
          margin={[16, 16]}
          containerPadding={[20, 20]}
          compactType="vertical"
          draggableHandle=".dashboard-drag-handle"
          isDraggable={layoutEditing}
          isResizable={layoutEditing}
          onBreakpointChange={(nextBreakpoint) => setBreakpoint(nextBreakpoint as DashboardBreakpoint)}
          onDragStop={(layout) => persistLayout(layout)}
          onResizeStop={(layout) => persistLayout(layout)}
        >
          {dashboard.layout.map((item) => {
            const widget = dashboard.widgets.find((candidate) => candidate.id === item.widgetId)
            const result = widget ? widgetResults.get(widget.id) : undefined
            if (!widget || !result) return null
            return (
              <div data-live-widget={widget.id} key={widget.id} data-grid={toGridItem(item)}>
                <DashboardWidgetCard editing={layoutEditing} result={result} widget={widget} />
              </div>
            )
          })}
        </ResponsiveDashboardGrid>
      </div>
    </div></RecordSurface>
  )
}

function toGridLayout(layout: DashboardLayoutItem[]): Layout {
  return layout.map(toGridItem)
}

function toGridItem(item: DashboardLayoutItem) {
  return {
    i: item.widgetId,
    x: item.x,
    y: item.y,
    w: item.width,
    h: item.height,
    minW: item.minWidth,
    minH: item.minHeight,
  }
}

function toSingleColumnLayout(layout: DashboardLayoutItem[]): Layout {
  let nextY = 0
  return layout.map((item) => {
    const next = {
      i: item.widgetId,
      x: 0,
      y: nextY,
      w: 1,
      h: item.height,
      minW: 1,
      minH: item.minHeight,
    }
    nextY += item.height
    return next
  })
}
