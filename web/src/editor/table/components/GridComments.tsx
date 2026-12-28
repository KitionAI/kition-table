/**
 * The comment threads on the grid (KitCommon CM-C8, a cell's corner): each open thread marked at the
 * top-right corner of its first cell, its cells framed (faintly at rest, stronger while its thread is
 * hovered, open or selected), the cells of a comment being written framed (dashed) until it is sent
 * or cancelled. Pressing a mark shows its thread beside its cells (`markers: 'kit'`), clear of them.
 * The grid answers the frame's comments here too (`CommentBridge`): the selection's anchor for New
 * Comment, and a thread's place chosen in the panel, scrolled to and selected.
 *
 * Threads are the table's own (`comment.list`, the frame's `useFrameComments`), anchored on records
 * and fields by their object ids (`lib/commentBridge.ts`); the marks follow the records and fields
 * wherever the view puts them (sorted, filtered, scrolled), and a thread whose records or fields do
 * not show in the view has no mark.
 */
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverAnchor, PopoverContent } from '@kition/tessera/ui'
import { CommentMarker, isMac, useFrameComments, type CommentAnchor } from '@kition/base/editor'
import type { DataField } from '../../types/dataDocument'
import type { GridView as GridCanvas } from '../canvas/gridView'
import type { GridInteraction } from '../canvas/interaction'
import type { GridEditing } from '../canvas/gridEditing'
import { cellArea, rangeArea, toScreen } from '../canvas/hitTest'
import type { Area } from '../canvas/axes'
import { cellSelection, boundsOf, selectedRecordIds } from '../canvas/selection'
import { FIELD, RECORD, TABLE, anchorParts, type CommentBridge, type CommentIds } from '../lib/commentBridge'

/** The most records one anchor names (the engine's `MAX_ANCHOR_IDS`, records and fields together). */
const MAX_IDS = 500
/** A mark's press target, in CSS pixels (Tessera's cell mark sits in its top-right corner). */
const MARK = 16

type Props = {
  bridge: CommentBridge
  tableId: number
  fields: DataField[]
  interaction: GridInteraction
  view: GridCanvas
  editing: GridEditing
}

/** A thread's place in the view: rows and columns of the grid. */
type Place = { rows: number[]; cols: number[]; wholeRecords: boolean; wholeFields: boolean }

/** The object ids → editor integers of every record and field the threads name, for this table. */
type Locals = { table: string | null; records: Map<string, number>; fields: Map<string, number> }

const EMPTY: Locals = { table: null, records: new Map(), fields: new Map() }

export function GridComments({ bridge, tableId, fields, interaction, view, editing }: Props) {
  const { t } = useTranslation('table')
  const comments = useFrameComments()
  const threads = comments?.threads
  const selected = comments?.selected ?? null
  const writing = comments?.shown ? ((comments.panelProps.newThread as CommentAnchor | null | undefined) ?? null) : null
  const latest = useRef({ fields, t })
  latest.current = { fields, t }
  // Redrawn when the grid moves (a scroll, a resize, new axes).
  const [, setTick] = useState(0)
  useEffect(() => {
    let frame = 0
    const off = interaction.onGeometry(() => {
      if (!frame) frame = requestAnimationFrame(() => {
        frame = 0
        setTick((tick) => tick + 1)
      })
    })
    return () => {
      off()
      cancelAnimationFrame(frame)
    }
  }, [interaction])
  const axesEpoch = view.currentAxes?.epoch ?? -1

  // The editor's integers of the records and fields the threads (and the comment being written) name.
  const [locals, setLocals] = useState<Locals>(EMPTY)
  const wanted = useMemo(() => {
    const ids = new Set<string>()
    for (const thread of threads ?? []) {
      const parts = anchorParts(thread.anchor as CommentAnchor)
      for (const id of [...parts.records, ...parts.fields]) ids.add(id)
    }
    const parts = anchorParts(writing)
    for (const id of [...parts.records, ...parts.fields]) ids.add(id)
    return [...ids].sort().join(' ')
  }, [threads, writing])
  useEffect(() => {
    let current = true
    const objects = wanted ? wanted.split(' ') : []
    bridge
      .ids({ tableId, objects })
      .then((answer) => {
        if (!current) return
        const records = new Map<string, number>()
        const found = new Map<string, number>()
        for (const [id, place] of answer.objects) {
          if (place.record != null) records.set(id, place.record)
          if (place.field != null) found.set(id, place.field)
        }
        setLocals({ table: answer.table, records, fields: found })
      })
      .catch(() => {
        if (current) setLocals(EMPTY)
      })
    return () => {
      current = false
    }
  }, [bridge, tableId, wanted, axesEpoch])

  /** Where `anchor` is in the view now, or null when it does not show (another table, gone, filtered out). */
  const placeOf = useCallback(
    (anchor: CommentAnchor | null | undefined): Place | null => {
      const parts = anchorParts(anchor)
      const rows = interaction.rows
      const axes = view.currentAxes
      if (!rows || !axes || !locals.table || parts.table !== locals.table) return null
      const shownRows = parts.records.map((id) => locals.records.get(id)).flatMap((record) => (record == null ? [] : [rows.rowOf(record)])).filter((row) => row >= 0)
      const shownCols = parts.fields.map((id) => locals.fields.get(id)).flatMap((field) => (field == null ? [] : [axes.columns.findIndex((column) => column.fieldId === field)])).filter((col) => col >= 0)
      const wholeRecords = parts.records.length > 0 && parts.fields.length === 0
      const wholeFields = parts.fields.length > 0 && parts.records.length === 0
      if ((parts.records.length && !shownRows.length) || (parts.fields.length && !shownCols.length)) return null
      return { rows: shownRows.sort((a, b) => a - b), cols: shownCols.sort((a, b) => a - b), wholeRecords, wholeFields }
    },
    [interaction, view, locals],
  )

  // ---- the grid's answers to the frame --------------------------------------------------------

  useEffect(() => {
    const ids = (records: number[]) => bridge.ids({ tableId, recordIds: records })
    /** A label of the place in the person's language: a cell, cells, records or fields. */
    const label = async (records: number[], fieldIds: number[], answer: CommentIds): Promise<string> => {
      const { fields: all, t: tr } = latest.current
      const title = (id: number) => all.find((field) => field.id === id)?.title ?? answer.fields.find(([field]) => field === id)?.[2] ?? ''
      const primary = all.find((field) => field.isPrimary)
      const name = async (record: number) => {
        if (!primary) return ''
        const [read] = await editing.data.records([record], [primary.name]).catch(() => [])
        const value = read?.values?.[primary.name]
        const text = typeof value === 'string' ? value : value == null ? '' : Array.isArray(value) ? value.map(String).join(', ') : String(value)
        return text.trim() || tr('cell.untitled')
      }
      const count = tr('footer.recordsCount', { count: records.length })
      if (!records.length) return fieldIds.slice(0, 3).map(title).join(', ') + (fieldIds.length > 3 ? '…' : '')
      if (!fieldIds.length) return records.length === 1 ? name(records[0]) : count
      const fieldsText = fieldIds.length === 1 ? title(fieldIds[0]) : `${title(fieldIds[0])}–${title(fieldIds[fieldIds.length - 1])}`
      return `${fieldsText} · ${records.length === 1 ? await name(records[0]) : count}`
    }
    const anchor = async (): Promise<CommentAnchor | null> => {
      // Words selected in the cell being edited, read before the editor can close (New Comment
      // moves the keyboard to the comment's field).
      const input = editing.input
      const words = interaction.editing && input.selectionEnd > input.selectionStart ? input.value.slice(input.selectionStart, input.selectionEnd).trim() : ''
      const rows = interaction.rows
      const axes = view.currentAxes
      if (!rows || !axes) return null
      const selection = interaction.selection
      let records: number[] = []
      let cols: number[] = []
      if (selection.kind === 'rows') records = selectedRecordIds(selection, rows)
      else if (selection.kind === 'columns') {
        for (let col = Math.min(selection.anchor, selection.focus); col <= Math.max(selection.anchor, selection.focus); col += 1) cols.push(col)
      } else {
        // The selected cells; with none, the active cell; with no active cell, the first record's
        // first cell, which is selected then so that the person sees where the comment goes (H2).
        let active = interaction.active
        if (!active || rows.recordId(active.row) == null) {
          const first = rows.firstRecord
          if (first < 0) return null
          active = { row: first, col: 0 }
          interaction.setActive(active, { scroll: true })
        }
        const bounds = selection.kind === 'cells' ? boundsOf(selection.anchor, selection.focus) : { top: active.row, bottom: active.row, left: active.col, right: active.col }
        for (let row = bounds.top; row <= bounds.bottom && records.length < MAX_IDS; row += 1) {
          const id = rows.recordId(row)
          if (id != null) records.push(id)
        }
        for (let col = bounds.left; col <= bounds.right; col += 1) cols.push(col)
      }
      const fieldIds = cols.flatMap((col) => {
        const field = axes.columns[col]?.fieldId
        return field == null ? [] : [field]
      })
      records = records.slice(0, Math.max(0, MAX_IDS - fieldIds.length))
      if (!records.length && !fieldIds.length) return null
      const answer = await ids(records)
      if (!answer.table) return null
      const recordIds = new Map(answer.records)
      const fieldIdsOf = new Map(answer.fields.map(([id, object]) => [id, object]))
      const recordObjects = records.flatMap((record) => {
        const object = recordIds.get(record)
        return object ? [`${RECORD}${object}`] : []
      })
      const fieldObjects = fieldIds.flatMap((field) => {
        const object = fieldIdsOf.get(field)
        return object ? [`${FIELD}${object}`] : []
      })
      const placed: CommentAnchor = { ids: [], page: `${TABLE}${answer.table}`, label: await label(records, fieldIds, answer) }
      if (recordObjects.length && fieldObjects.length === 1) {
        placed.ids = recordObjects
        placed.field = fieldObjects[0]
        // Words selected in the cell being edited: the thread is on the cell and quotes them.
        if (words && recordObjects.length === 1) placed.quote = words.slice(0, 2000)
      } else placed.ids = [...recordObjects, ...fieldObjects]
      return placed.ids.length ? placed : null
    }
    const reveal = async (target: CommentAnchor): Promise<boolean> => {
      const parts = anchorParts(target)
      const answer = await bridge.ids({ tableId, objects: [...parts.records, ...parts.fields] })
      const rows = interaction.rows
      const axes = view.currentAxes
      if (!rows || !axes || parts.table !== answer.table) return false
      const byId = new Map(answer.objects)
      const shownRows = parts.records.flatMap((id) => {
        const record = byId.get(id)?.record
        const row = record == null ? -1 : rows.rowOf(record)
        return row >= 0 ? [row] : []
      })
      const shownCols = parts.fields.flatMap((id) => {
        const field = byId.get(id)?.field
        const col = field == null ? -1 : axes.columns.findIndex((column) => column.fieldId === field)
        return col >= 0 ? [col] : []
      })
      if (parts.records.length && !shownRows.length) return false
      if (parts.fields.length && !shownCols.length) return false
      const top = Math.min(...shownRows)
      const bottom = Math.max(...shownRows)
      const left = shownCols.length ? Math.min(...shownCols) : 0
      const right = shownCols.length ? Math.max(...shownCols) : 0
      if (!parts.fields.length) {
        interaction.setSelection({ kind: 'rows', ranges: shownRows.map((row) => [row, row] as [number, number]) }, { row: top, col: 0 })
        interaction.scrollToCell({ row: top, col: 0 })
      } else if (!parts.records.length) {
        interaction.setSelection({ kind: 'columns', anchor: left, focus: right }, { row: rows.firstRecord, col: left })
        interaction.scrollToCell({ row: Math.max(0, rows.firstRecord), col: left })
      } else {
        interaction.setSelection(cellSelection({ row: top, col: left }, { row: bottom, col: right }), { row: top, col: left })
        interaction.scrollToCell({ row: top, col: left })
      }
      view.scroller.focus({ preventScroll: true })
      return true
    }
    const selectField = (fieldId: number) => {
      const axes = view.currentAxes
      const col = axes ? axes.columns.findIndex((column) => column.fieldId === fieldId) : -1
      if (col < 0) return
      interaction.setSelection({ kind: 'columns', anchor: col, focus: col }, { row: Math.max(0, interaction.rows?.firstRecord ?? 0), col })
    }
    const grid = { tableId, anchor, reveal, selectField }
    bridge.grid = grid
    return () => {
      if (bridge.grid === grid) bridge.grid = null
    }
  }, [bridge, tableId, interaction, view, editing])

  // A place chosen in the panel while another table showed: revealed once this grid has its rows.
  useEffect(() => {
    if (!bridge.pending || !interaction.rows || !view.currentAxes || !locals.table) return
    const pending = bridge.take(locals.table)
    if (pending) void bridge.grid?.reveal(pending)
  }, [bridge, interaction, view, locals.table, axesEpoch])

  // New Comment's key (Cmd+Alt+M, Ctrl+Alt+M outside the Mac) while the keyboard is in the grid:
  // the grid keeps it in its own text field, where the frame leaves keys to the field.
  const startNew = comments?.canComment ? comments.startNew : null
  useEffect(() => {
    if (!startNew) return undefined
    const mac = isMac()
    const onKey = (event: KeyboardEvent) => {
      const mod = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey
      if (!mod || !event.altKey || event.shiftKey || event.code !== 'KeyM' || event.isComposing) return
      event.preventDefault()
      startNew()
    }
    const input = editing.input
    input.addEventListener('keydown', onKey)
    return () => input.removeEventListener('keydown', onKey)
  }, [startNew, editing])

  // H10: when the field of a new comment closes (sent, or Escape), the keys go back to the grid,
  // unless the person has put the focus somewhere else meanwhile.
  const wasWriting = useRef(false)
  useEffect(() => {
    const now = writing != null
    const closed = wasWriting.current && !now
    wasWriting.current = now
    if (!closed) return undefined
    // The panel settles over the next frames (the new thread listed and selected); the keys go
    // back to the grid while nothing outside the panel has taken them.
    const home = () => {
      const focused = document.activeElement
      // The frame's own root (where it parks the keys when a field goes) counts as nowhere.
      if (!focused || focused === document.body || focused.classList.contains('kui-app') || focused.closest('[data-testid$="-comments-panel"]')) view.scroller.focus({ preventScroll: true })
    }
    home()
    const timers = [80, 250, 500].map((ms) => setTimeout(home, ms))
    return () => timers.forEach(clearTimeout)
  }, [writing, view])

  // ---- what the grid shows ----------------------------------------------------------------------

  const [hovered, setHovered] = useState<string | null>(null)
  const [opened, setOpened] = useState<string | null>(null)
  const axes = view.currentAxes
  const rows = interaction.rows
  if (!comments || !axes || !rows) return null
  /** The thread beside its mark closed: no longer selected, so choosing it in the panel shows its place. */
  const closeThread = (id: string) => {
    setOpened((was) => (was === id ? null : was))
    if (comments.selected === id) comments.select(null)
  }
  const viewport = view.viewport

  /** The screen rectangle of a place (its visible part), or null. */
  const areaOf = (place: Place): Area | null => {
    let area: Area
    if (place.wholeFields) {
      const a = axes.columns[place.cols[0]]
      const b = axes.columns[place.cols[place.cols.length - 1]]
      if (!a || !b) return null
      area = { x: a.x, y: axes.headerHeight, width: b.x + b.width - a.x, height: axes.rowTop(rows.count) - axes.headerHeight }
    } else if (place.wholeRecords) {
      const top = place.rows[0]
      const bottom = place.rows[place.rows.length - 1]
      const last = axes.columns[axes.columns.length - 1]
      area = { x: axes.rowHeadWidth, y: axes.rowTop(top), width: (last ? last.x + last.width : axes.rowHeadWidth) - axes.rowHeadWidth, height: axes.rowTop(bottom + 1) - axes.rowTop(top) }
    } else area = rangeArea(axes, place.rows[0], place.rows[place.rows.length - 1], place.cols[0], place.cols[place.cols.length - 1])
    const parts = toScreen(axes, viewport, area)
    if (!parts.length) return null
    const left = Math.min(...parts.map((part) => part.x))
    const top = Math.min(...parts.map((part) => part.y))
    return { x: left, y: top, width: Math.max(...parts.map((part) => part.x + part.width)) - left, height: Math.max(...parts.map((part) => part.y + part.height)) - top }
  }
  /** The top-right corner of a place's first cell on the screen, when it shows; a field's header for whole fields. */
  const cornerOf = (place: Place): { x: number; y: number } | null => {
    const col = place.wholeRecords ? 0 : place.cols[0]
    const column = axes.columns[col]
    if (!column) return null
    const doc = place.wholeFields ? { x: column.x, y: 0, width: column.width, height: axes.headerHeight } : cellArea(axes, { row: place.rows[0], col })
    const x = doc.x + doc.width - (column.frozen ? 0 : viewport.scrollX)
    const y = doc.y - (place.wholeFields ? 0 : viewport.scrollY)
    const shown = toScreen(axes, viewport, doc).some((part) => Math.abs(part.x + part.width - x) < 0.5 && Math.abs(part.y - y) < 0.5)
    return shown ? { x, y } : null
  }

  const open = (threads ?? []).filter((thread) => !thread.resolved || thread.id === selected)
  const placed = open.flatMap((thread) => {
    const place = placeOf(thread.anchor as CommentAnchor)
    return place ? [{ thread, place, area: areaOf(place), corner: cornerOf(place) }] : []
  })
  const pendingPlace = writing ? placeOf(writing) : null
  const pending = pendingPlace ? areaOf(pendingPlace) : null
  const box = (area: Area) => ({ left: area.x, top: area.y, width: area.width, height: area.height })

  return (
    <div className="ktable-comment-layer" aria-hidden={false}>
      {pending ? <div className="ktable-comment-pending" style={box(pending)} data-testid="ktable-comment-pending" /> : null}
      {placed.map(({ thread, place, area }) => {
        if (!area) return null
        const strong = hovered === thread.id || opened === thread.id || selected === thread.id
        const single = place.rows.length <= 1 && place.cols.length <= 1 && !place.wholeRecords && !place.wholeFields
        if (single && !strong) return null
        return <div key={`range-${thread.id}`} className="ktable-comment-range" data-strong={strong || undefined} style={box(area)} data-testid="ktable-comment-range" data-thread={thread.id} />
      })}
      {placed.map(({ thread, area, corner }) => {
        const props = comments.markerProps(thread.id)
        if (!props || !corner) return null
        const { renderThread, onPress, ...marked } = props
        return (
          <Fragment key={thread.id}>
            {renderThread && area ? (
              <Popover open={opened === thread.id} onOpenChange={(next) => { if (!next) closeThread(thread.id) }}>
                <PopoverAnchor asChild>
                  <div className="ktable-comment-area" style={box(area)} aria-hidden="true" />
                </PopoverAnchor>
                <PopoverContent
                  className="kui-comment-popover"
                  side="right"
                  align="start"
                  sideOffset={6}
                  // A press on the thread's own mark toggles it (below), not a press outside.
                  onInteractOutside={(event) => {
                    if (event.target instanceof Element && event.target.closest('.ktable-comment-marker')?.getAttribute('data-thread') === thread.id) event.preventDefault()
                  }}
                  data-testid={props.testId ? `${props.testId}-popover` : undefined}
                >
                  {opened === thread.id ? renderThread(() => closeThread(thread.id)) : null}
                </PopoverContent>
              </Popover>
            ) : null}
            <div
              className="ktable-comment-marker"
              style={{ left: corner.x - MARK, top: corner.y, width: MARK, height: MARK }}
              data-testid="ktable-comment-marker"
              data-thread={thread.id}
              onPointerEnter={() => setHovered(thread.id)}
              onPointerLeave={() => setHovered((was) => (was === thread.id ? null : was))}
              onPointerDown={(event) => event.stopPropagation()}
              // The whole target opens the thread, not only the corner the mark draws.
              onClick={(event) => {
                if (event.target === event.currentTarget) event.currentTarget.querySelector('button')?.click()
              }}
            >
              <CommentMarker
                {...marked}
                variant="cell"
                label={t('comments.thread', { count: thread.comments.length })}
                onPress={(event) => {
                  onPress?.(event)
                  if (renderThread) setOpened((was) => (was === thread.id ? null : thread.id))
                }}
              />
            </div>
          </Fragment>
        )
      })}
    </div>
  )
}
