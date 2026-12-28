import { useRef, useState, type DragEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { GalleryHorizontalEndIcon as GalleryHorizontalEnd, GripVerticalIcon as GripVertical, PlusIcon as Plus } from '@kition/tessera/icons/react'
import type { DataAttachment, DataField, DataRecord, DataRecordValue } from '../../types/dataDocument'
import { coerceValue, displayValue, findImageLikeString, normalizeAttachmentValue } from '../lib/tableEditorShared'
import { cn } from '../../../lib/cn'

import { DataCellDisplay, DataInlineCell } from './TableEditorCells'
import { GalleryCover } from './GalleryCover'
import { Badge, Button, IconButton } from '@kition/base/editor'
import { Gallery } from '@kition/tessera/ui'

export function KanbanView({
  readOnly = false,
  fields,
  groupField,
  groups,
  primaryField,
  canMoveCards,
  draggingRecordId,
  dragOverRecordId,
  dragOverGroup,
  onDragStart,
  onDragEnd,
  onDragOverRecord,
  onDragOverGroup,
  onMoveRecord,
  onAddRecord,
  onOpenRecord,
  onOpenDocument,
  onPreviewAttachments,
  tableId,
  onRegenerate,
}: {
  readOnly?: boolean
  fields: DataField[]
  groupField: DataField | null
  groups: Array<[string, DataRecord[]]>
  primaryField: DataField | null
  canMoveCards: boolean
  draggingRecordId: number | null
  dragOverRecordId: number | null
  dragOverGroup: string
  onDragStart: (recordId: number) => void
  onDragEnd: () => void
  onDragOverRecord: (recordId: number | null) => void
  onDragOverGroup: (group: string) => void
  onMoveRecord: (recordId: number, group: string, targetRecordId?: number) => void
  onAddRecord: (group: string) => void
  onOpenRecord: (record: DataRecord) => void
  onOpenDocument?: (path: string) => void
  onPreviewAttachments: (items: DataAttachment[], index: number) => void
  tableId: number
  onRegenerate?: (record: DataRecord, field: DataField) => void
}) {
  const { t } = useTranslation('table')
  const suppressCardClickRef = useRef(false)
  const previewFields = fields.filter((field) => field.name !== primaryField?.name && field.name !== groupField?.name).slice(0, 3)

  function startCardDrag(event: DragEvent<HTMLElement>, recordId: number) {
    if (!canMoveCards) return
    suppressCardClickRef.current = true
    event.dataTransfer.effectAllowed = 'move'
    event.dataTransfer.setData('text/plain', String(recordId))
    const card = event.currentTarget.closest('.data-inline-kanban-card')
    if (card instanceof HTMLElement) {
      event.dataTransfer.setDragImage(card, 18, 18)
    }
    onDragStart(recordId)
  }

  return (
    <div className="data-inline-kanban">
      {groups.map(([group, records]) => (
        <section
          key={group}
          className={cn('data-inline-kanban-column', dragOverGroup === group && 'is-drop-target')}
          onDragOver={(event) => {
            if (!canMoveCards || draggingRecordId === null) return
            event.preventDefault()
            event.dataTransfer.dropEffect = 'move'
            onDragOverGroup(group)
            onDragOverRecord(null)
          }}
          onDragLeave={() => {
            if (dragOverGroup === group) onDragOverGroup('')
          }}
          onDrop={(event) => {
            if (readOnly) return
            event.preventDefault()
            const sourceId = Number(event.dataTransfer.getData('text/plain') || draggingRecordId)
            onDragEnd()
            if (Number.isFinite(sourceId)) onMoveRecord(sourceId, group)
          }}
        >
          <header>
            <span>{group}</span>
            <Badge>{records.length}</Badge>
          </header>
          <div className="data-inline-kanban-cards">
            {records.map((record) => (
              <article
                key={record.id} data-live-record={record.id}
                className={cn('data-inline-kanban-card', draggingRecordId === record.id && 'is-dragging', dragOverRecordId === record.id && 'is-drag-over', canMoveCards && 'is-draggable')}
                draggable={canMoveCards}
                onDragStart={(event) => startCardDrag(event, record.id)}
                onDragOver={(event) => {
                  if (!canMoveCards || draggingRecordId === null || draggingRecordId === record.id) return
                  event.preventDefault()
                  event.stopPropagation()
                  event.dataTransfer.dropEffect = 'move'
                  onDragOverGroup(group)
                  onDragOverRecord(record.id)
                }}
                onDragLeave={() => {
                  if (dragOverRecordId === record.id) onDragOverRecord(null)
                }}
                onDrop={(event) => {
                  if (!canMoveCards || draggingRecordId === null || draggingRecordId === record.id) return
                  event.preventDefault()
                  event.stopPropagation()
                  const sourceId = Number(event.dataTransfer.getData('text/plain') || draggingRecordId)
                  onDragEnd()
                  if (Number.isFinite(sourceId)) onMoveRecord(sourceId, group, record.id)
                }}
                onDragEnd={onDragEnd}
                onClick={() => {
                  if (suppressCardClickRef.current) {
                    suppressCardClickRef.current = false
                    return
                  }
                  onOpenRecord(record)
                }}
              >
                <div className="data-inline-kanban-card-head">
                  {!readOnly && <IconButton
                    icon={GripVertical}
                    label={canMoveCards ? t('views.dragCard') : t('views.dragCardDisabled')}
                    size="2xs"
                    className="data-inline-kanban-drag-handle"
                    draggable={canMoveCards}
                    onClick={(event) => event.stopPropagation()}
                    onDragStart={(event) => {
                      event.stopPropagation()
                      startCardDrag(event, record.id)
                    }}
                    onDragEnd={(event) => {
                      event.stopPropagation()
                      onDragEnd()
                    }}
                  />}
                  <strong data-live-field={primaryField?.id}>{primaryField ? displayValue(record.values?.[primaryField.name] ?? null) || t('views.untitled') : t('views.untitled')}</strong>
                </div>
                {previewFields.map((field) => (
                  <div key={field.id} data-live-field={field.id} className="data-inline-kanban-meta">
                    <span>{field.title}</span>
                    <DataCellDisplay
                      readOnly={readOnly}
                      field={field}
                      value={record.values?.[field.name] ?? null}
                      onPreviewAttachments={onPreviewAttachments}
                      onOpenDocument={onOpenDocument}
                      tableId={tableId}
                      recordId={record.id}
                      onRegenerate={onRegenerate ? (f) => onRegenerate(record, f) : undefined}
                    />
                  </div>
                ))}
              </article>
            ))}
            {!readOnly && <Button variant="ghost" size="sm" className="data-inline-kanban-add" onClick={() => onAddRecord(group)}>
              <Plus className="size-4" />{t('views.new')}
            </Button>}
          </div>
        </section>
      ))}
    </div>
  )
}

export function CalendarView({
  readOnly = false,
  records,
  fields,
  primaryField,
  dateField,
  onAddRecord,
  onOpenRecord,
  onOpenDocument,
  onPreviewAttachments,
  tableId,
  onRegenerate,
}: {
  readOnly?: boolean
  records: DataRecord[]
  fields: DataField[]
  primaryField: DataField | null
  dateField: DataField | null
  onAddRecord: () => void
  onOpenRecord: (record: DataRecord) => void
  onOpenDocument?: (path: string) => void
  onPreviewAttachments: (items: DataAttachment[], index: number) => void
  tableId: number
  onRegenerate?: (record: DataRecord, field: DataField) => void
}) {
  const { t } = useTranslation('table')
  const previewFields = fields.filter((field) => field.id !== primaryField?.id && field.id !== dateField?.id).slice(0, 2)
  return (
    <div className="data-inline-calendar">
      <div className="data-inline-calendar-head">
        <div>
          <strong>{dateField ? t('views.calendarByField', { title: dateField.title }) : t('views.calendarNeedsDate')}</strong>
          <span>{t('views.scheduledRecords', { count: records.length })}</span>
        </div>
        {!readOnly && <Button size="md" variant="secondary" onClick={onAddRecord}><Plus className="size-4" />{t('views.new')}</Button>}
      </div>
      <div className="data-inline-calendar-list">
        {records.map((record) => (
          <article key={record.id} data-live-record={record.id} className="data-inline-calendar-item" onClick={() => onOpenRecord(record)}>
            <div className="data-inline-calendar-date">{dateField ? displayValue(record.values?.[dateField.name] ?? null) || t('views.noDate') : t('views.noDate')}</div>
            <div className="data-inline-calendar-card">
              <strong data-live-field={primaryField?.id}>{primaryField ? displayValue(record.values?.[primaryField.name] ?? null) || t('views.untitled') : t('views.untitled')}</strong>
              <div>
                {previewFields.map((field) => (
                  <DataCellDisplay
                    readOnly={readOnly}
                    key={field.id}
                    field={field}
                    value={record.values?.[field.name] ?? null}
                    onPreviewAttachments={onPreviewAttachments}
                    onOpenDocument={onOpenDocument}
                    tableId={tableId}
                    recordId={record.id}
                    onRegenerate={onRegenerate ? (f) => onRegenerate(record, f) : undefined}
                  />
                ))}
              </div>
            </div>
          </article>
        ))}
      </div>
    </div>
  )
}

export function GalleryView({
  readOnly = false,
  documentId,
  records,
  fields,
  primaryField,
  coverField,
  onOpenRecord,
  onOpenDocument,
  onPreviewAttachments,
  tableId,
  onRegenerate,
}: {
  readOnly?: boolean
  /** The document whose attachments the covers read. */
  documentId: number | null
  records: DataRecord[]
  fields: DataField[]
  primaryField: DataField | null
  coverField: DataField | null
  onOpenRecord: (record: DataRecord) => void
  onOpenDocument?: (path: string) => void
  onPreviewAttachments: (items: DataAttachment[], index: number) => void
  tableId: number
  onRegenerate?: (record: DataRecord, field: DataField) => void
}) {
  const { t } = useTranslation('table')
  const previewFields = fields.filter((field) => field.id !== primaryField?.id && field.id !== coverField?.id).slice(0, 4)
  const titleOf = (record: DataRecord, empty: string) => (primaryField ? displayValue(record.values?.[primaryField.name] ?? null) || empty : empty)
  // The records as a Tessera Gallery of cards (one tab stop, the arrows move between cards): a
  // click, Enter or Space on a card opens its record; a press on its cover previews the cover, and
  // the controls in its fields are their own.
  return (
    <Gallery
      label={t('viewTypes.galleryView')}
      cell="card"
      fill
      cellSize={{ width: 220, height: 'auto' }}
      gap={16}
      className="data-inline-gallery"
      onPick={(key) => {
        const record = records.find((candidate) => String(candidate.id) === key)
        if (record) onOpenRecord(record)
      }}
      items={records.map((record) => {
        const coverValue = coverField ? record.values?.[coverField.name] ?? null : null
        const coverAttachments = coverField ? normalizeAttachmentValue(coverValue) : []
        const coverSrc = coverField
          ? coverAttachments.length
            ? findImageLikeString(coverAttachments[0])
            : findImageLikeString(coverValue)
          : ''
        const coverName = titleOf(record, t('views.galleryCover'))
        return {
          key: String(record.id),
          label: titleOf(record, t('views.untitled')),
          title: null,
          // A card with a picture: the card's cover part (its own button, filling the preview): a
          // press, Enter or Space on it previews the picture, not the record.
          cover: coverSrc
            ? {
                content: <GalleryCover url={coverSrc} documentId={documentId} label={coverName} />,
                label: coverName,
                onPress: () => onPreviewAttachments(coverAttachments.length ? coverAttachments : [{ name: coverName, url: coverSrc }], 0),
              }
            : undefined,
          preview: (
            <div className="data-inline-gallery-cover">
              <GalleryHorizontalEnd className="size-5" />
            </div>
          ),
          body: (
            <>
              <strong data-live-field={primaryField?.id}>{titleOf(record, t('views.untitled'))}</strong>
              {coverField ? (
                <div className="data-inline-gallery-meta">
                  <span>{t('views.cover')}</span>
                  <span className={cn(coverSrc ? 'text-emerald-600 dark:text-emerald-300' : 'text-muted-foreground')}>{coverSrc ? coverField.title : t('views.empty')}</span>
                </div>
              ) : null}
              {previewFields.map((field) => (
                <div key={field.id} data-live-field={field.id} className="data-inline-gallery-meta">
                  <span>{field.title}</span>
                  <DataCellDisplay
                    readOnly={readOnly}
                    field={field}
                    value={record.values?.[field.name] ?? null}
                    onPreviewAttachments={onPreviewAttachments}
                    onOpenDocument={onOpenDocument}
                    tableId={tableId}
                    recordId={record.id}
                    onRegenerate={onRegenerate ? (f) => onRegenerate(record, f) : undefined}
                  />
                </div>
              ))}
            </>
          ),
        }
      })}
    />
  )
}
