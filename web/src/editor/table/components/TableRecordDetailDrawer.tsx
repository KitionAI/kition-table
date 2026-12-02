import { RecordSurface } from '../../../RecordCollaboration'
import type { ApiTimestamp } from '../../types/base'
import { toEpochMs } from '../../lib/timestamps'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ArrowRightIcon as ArrowRight, ChevronDownIcon as ChevronDown, ChevronUpIcon as ChevronUp, ClipboardListIcon as ClipboardList, LinkIcon, TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import type { DataAttachment, DataField, DataRecord, DataRecordValue, LinkRef, RecordHistoryEntry } from '../../types/dataDocument'
import { useTableDataSource } from '../ports/TableDataSource'
import { useTableLocale } from '../ports/TableHost'
import { displayValue } from '../lib/tableEditorShared'
import { buildRecordDeepLink } from '../lib/recordUrl'

import { DataCellDisplay, DataInlineCell, LinkFieldEditor } from './TableEditorCells'
import { Button, Disclosure, IconButton, Sheet } from '@kition/sdk/editor'

export function RecordDetailDrawer({
  readOnly = false,
  record,
  fields,
  primaryField,
  documentId,
  tableId,
  historyOpen,
  onHistoryOpenChange,
  navIndex,
  navTotal,
  canNavigatePrev,
  canNavigateNext,
  onPreviewAttachments,
  onOpenDocument,
  onClose,
  onDelete,
  onUpdate,
  onReplaceLinks,
  onNavigatePrev,
  onNavigateNext,
}: {
  readOnly?: boolean
  record: DataRecord
  fields: DataField[]
  primaryField: DataField | null
  documentId: number
  tableId: number
  historyOpen: boolean
  onHistoryOpenChange: (open: boolean) => void
  navIndex?: number
  navTotal?: number
  canNavigatePrev?: boolean
  canNavigateNext?: boolean
  onPreviewAttachments: (items: DataAttachment[], index: number) => void
  onOpenDocument?: (path: string) => void
  onClose: () => void
  onDelete: () => void
  onUpdate: (field: DataField, value: DataRecordValue, originalText?: string) => unknown
  onReplaceLinks?: (field: DataField, rowKeys: string[]) => Promise<LinkRef[] | null>
  onNavigatePrev?: () => void
  onNavigateNext?: () => void
}) {
  const { t } = useTranslation('table')
  const source = useTableDataSource()
  const [copied, setCopied] = useState(false)

  const handleCopyLink = useCallback(async () => {
    const link = buildRecordDeepLink(documentId, tableId, record.row_key)
    try {
      await navigator.clipboard.writeText(link)
      setCopied(true)
      setTimeout(() => setCopied(false), 1500)
    } catch {
      setCopied(false)
    }
  }, [documentId, tableId, record.row_key])

  const title = primaryField ? displayValue(record.values?.[primaryField.name] ?? null) || t('drawer.untitled') : t('drawer.untitled')
  // The Sheet takes Escape (Tessera's layer stack) and closes; the editor around it must not take
  // the same Escape too (in Focus it would leave Focus as well).
  const sheetRef = useRef<HTMLDivElement | null>(null)
  useEffect(() => {
    if (historyOpen) sheetRef.current?.querySelector('.data-inline-record-history')?.scrollIntoView({ block: 'nearest' })
  }, [historyOpen, record.id])
  useEffect(() => {
    const sheet = sheetRef.current?.closest('.kui-sheet')
    if (!sheet) return undefined
    const keep = (event: Event) => {
      if ((event as KeyboardEvent).key === 'Escape') event.preventDefault()
    }
    sheet.addEventListener('keydown', keep)
    return () => sheet.removeEventListener('keydown', keep)
  }, [])

  // A record beside the work, on Tessera's Sheet, not modal and placed in the editor's area (as the
  // drawer was before it was a Sheet): the records behind it stay usable, and opening another
  // record shows that one in it. Its title is the record's; its close button and an Escape pressed
  // in it close it; the focus moves into it as it opens and back as it closes. Moving to the
  // previous or next record, copying its link and its history are in the bar under the title (the
  // Sheet's header holds the title and its close button only).
  return (
    <Sheet open modal={false} within="container" onClose={onClose} title={title} label={title} width={380} testId="ktable-record-drawer" footer={!readOnly &&
      <Button size="md" variant="danger" onClick={onDelete}>
        <Trash2 className="size-4" />{t('drawer.deleteRecord')}
      </Button>
    }>
      <RecordSurface tableId={tableId} recordId={record.id}><div ref={sheetRef} className="data-inline-record-drawer">
        <div className="data-inline-record-drawer-bar">
          <span className="data-inline-record-drawer-id">{t('drawer.recordId', { id: record.id })}</span>
          <div className="data-inline-record-drawer-actions">
            {typeof navIndex === 'number' && typeof navTotal === 'number' ? (
              <span className="data-inline-record-drawer-nav-count">{navIndex + 1} / {navTotal}</span>
            ) : null}
            <IconButton
              icon={ChevronUp}
              label={t('drawer.previousRecord')}
              size="xs"
              disabled={!canNavigatePrev || !onNavigatePrev}
              onClick={() => onNavigatePrev?.()}
            />
            <IconButton
              icon={ChevronDown}
              label={t('drawer.nextRecord')}
              size="xs"
              disabled={!canNavigateNext || !onNavigateNext}
              onClick={() => onNavigateNext?.()}
            />
            <IconButton
              icon={LinkIcon}
              label={copied ? t('drawer.copied') : t('drawer.copyRecordLink')}
              size="xs"
              onClick={() => void handleCopyLink()}
            />
          </div>
        </div>
        <div className="data-inline-record-fields">
          {fields.map((field) => (
            <label key={record.row_key + field.id} data-live-field={field.id}>
              <span>{field.title}</span>
              {readOnly ? (
                <DataCellDisplay
                  readOnly
                  field={field}
                  value={record.values?.[field.name] ?? null}
                  onPreviewAttachments={onPreviewAttachments}
                  onOpenDocument={onOpenDocument}
                />
              ) : field.type === 'link_to_record' && onReplaceLinks ? (
                <LinkFieldEditor
                  field={field}
                  value={record.values?.[field.name] ?? null}
                  documentId={documentId}
                  tableId={tableId}
                  onReplace={(rowKeys) => onReplaceLinks(field, rowKeys)}
                />
              ) : (
                <DataInlineCell
                  collaboration={source.collaboration}
                  field={field}
                  value={record.values?.[field.name] ?? null}
                  documentId={documentId}
                  tableId={tableId}
                  recordId={record.id}
                  onPreviewAttachments={onPreviewAttachments}
                  onOpenDocument={onOpenDocument}
                  onCommit={(value, originalText) => onUpdate(field, value, originalText)}
                />
              )}
            </label>
          ))}
        </div>

        <Disclosure
          className="data-inline-record-history"
          title={
            <span className="data-inline-record-history-title">
              <ClipboardList className="size-4" />
              {t('drawer.history')}
            </span>
          }
          open={historyOpen}
          onOpenChange={onHistoryOpenChange}
        >
          <RecordHistoryPanel
            documentId={documentId}
            tableId={tableId}
            recordId={record.id}
            fields={fields}
          />
        </Disclosure>
      </div></RecordSurface>
    </Sheet>
  )
}

function RecordHistoryPanel({
  documentId,
  tableId,
  recordId,
  fields,
}: {
  documentId: number
  tableId: number
  recordId: number
  fields: DataField[]
}) {
  const { t } = useTranslation('table')
  const locale = useTableLocale()
  const dataSource = useTableDataSource()
  const [entries, setEntries] = useState<RecordHistoryEntry[]>([])
  const [kept, setKept] = useState(true)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    dataSource.records.history({ documentId, tableId, recordId, limit: 50 })
      .then((response) => {
        if (cancelled) return
        setEntries(response.items || [])
        setKept(response.kept !== false)
      })
      .catch((err) => {
        if (cancelled) return
        setError(err instanceof Error ? err.message : t('drawer.loadHistoryFailed'))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [dataSource, documentId, tableId, recordId])

  const fieldById = new Map(fields.map((field) => [field.id, field] as const))

  if (loading) {
    return <div className="data-inline-record-history-empty">{t('drawer.loadingHistory')}</div>
  }
  if (error) {
    return <div className="data-inline-record-history-empty">{error}</div>
  }
  // Without the host's history store only this session's changes are known: said, not hidden.
  const sessionOnly = kept ? null : <div>{t('drawer.historySessionOnly')}</div>
  if (entries.length === 0) {
    return (
      <>
        {sessionOnly}
        <div className="data-inline-record-history-empty">{t('drawer.noHistory')}</div>
      </>
    )
  }
  return (
    <>
      {sessionOnly}
      <ol className="data-inline-record-history-list">
        {entries.map((entry) => {
          const field = entry.field_id ? fieldById.get(entry.field_id) : null
          const fieldLabel = field?.title || (entry.field_id ? t('drawer.fieldId', { id: entry.field_id }) : null)
          return (
            <li key={entry.id} className="data-inline-record-history-item">
              <div className="data-inline-record-history-meta">
                <span className={`data-inline-record-history-action data-inline-record-history-action--${entry.action}`}>
                  {t(`drawer.historyAction.${entry.action}`, { defaultValue: entry.action })}
                </span>
                {fieldLabel ? <span className="data-inline-record-history-field">{fieldLabel}</span> : null}
                {entry.actor ? <span className="data-inline-record-history-actor">{entry.actor}</span> : null}
                <span className="data-inline-record-history-time">{formatHistoryTime(entry.created_at, locale)}</span>
              </div>
              {entry.action === 'update' && entry.field_id ? (
                <div className="data-inline-record-history-diff">
                  <span className="data-inline-record-history-before">{displayValue(entry.before as DataRecordValue) || '∅'}</span>
                  <ArrowRight className="data-inline-record-history-arrow size-3 shrink-0" aria-hidden />
                  <span className="data-inline-record-history-after">{displayValue(entry.after as DataRecordValue) || '∅'}</span>
                </div>
              ) : null}
            </li>
          )
        })}
      </ol>
    </>
  )
}

function formatHistoryTime(raw: ApiTimestamp, locale: string): string {
  if (!raw) return ''
  const date = new Date(toEpochMs(raw))
  if (Number.isNaN(date.getTime())) return String(raw)
  return date.toLocaleString(locale)
}
