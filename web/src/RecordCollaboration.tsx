import { useEffect, useRef, type ReactNode } from 'react'
import { CollaborationOverlay, kitPresence, type CollaborationLocate, type KitPresence } from '@kition/base/editor'
import { cellObject, type TableCollaboration } from './collaboration'
import { textRect, usePeerPlaces } from './GridCollaboration'
import { useTableDataSource } from './editor/table/ports/TableDataSource'

type Surface = { children: ReactNode; tableId: number; viewId?: number; recordId?: number; dashboardId?: string }

export function RecordSurface(props: Surface) {
  const session = useTableDataSource().collaboration
  return session ? <MarkedRecords {...props} session={session} /> : <>{props.children}</>
}

function MarkedRecords({children, tableId, viewId, recordId, dashboardId, session}: Surface & {session: TableCollaboration}) {
  const surface = useRef<HTMLDivElement>(null)
  const places = usePeerPlaces(session, tableId, 0)
  useEffect(() => {
    const root = surface.current
    let generation = 0
    async function publish(event: Event) {
      const token = ++generation
      const el = event.target
      if (!(el instanceof Element)) return
      if (dashboardId) {
        kitPresence(session.host).set({selection:[dashboardId]})
        return
      }
      const row = el.closest<HTMLElement>('[data-live-record], [data-gallery-key]')
      const record = recordId ?? Number(row?.dataset.liveRecord ?? row?.dataset.galleryKey)
      if (!Number.isFinite(record)) return
      const ids = await session.ids({tableId, recordIds:[record]})
      if (token !== generation || !ids.table || !ids.records.length) return
      const key = ids.records[0][1]
      const field = ids.fields.find(([id]) => id === Number(el.closest<HTMLElement>('[data-live-field]')?.dataset.liveField))
      const object = field ? cellObject(ids.table, key, field[1]) : key
      const presence: KitPresence = {selection:[object]}
      if (field && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && el.selectionStart != null) {
        const position = (offset: number) => ({object, field:'text', offset:Array.from(el.value.slice(0,offset)).length})
        const start = position(el.selectionStart)
        const end = position(el.selectionEnd)
        presence.caret = el.selectionDirection === 'backward' ? start : end
        if (start.offset !== end.offset) presence.textRange = {anchor:presence.caret === start ? end : start, focus:presence.caret}
      }
      kitPresence(session.host).set(presence)
    }
    const listen = (event: Event) => { void publish(event).catch(() => {}) }
    const events = ['focusin','pointerdown','select','keyup','input']
    for (const event of events) root.addEventListener(event,listen)
    return () => {
      generation++
      for (const event of events) root.removeEventListener(event,listen)
    }
  }, [session,tableId,recordId,dashboardId])
  const locate: CollaborationLocate = target => {
    const pos = typeof target === 'string' ? null : 'offset' in target ? target : target.focus
    const place = places.get(typeof target === 'string' ? target : pos.object)
    const root = surface.current
    if (!root || !place) return null
    if (place.dashboard != null && place.dashboard !== dashboardId) return null
    if (dashboardId && !place.document && !place.dashboard) return null
    let row: HTMLElement = root
    if (place.widget != null) {
      const widget = root.querySelector<HTMLElement>('[data-live-widget="' + CSS.escape(place.widget) + '"]')
      if (!widget) return null
      row = widget
    }
    if (place.record != null) {
      if (recordId != null && recordId !== place.record) return null
      row = recordId === place.record ? root : root.querySelector(`[data-live-record="${place.record}"], .kui-gallery-item[data-gallery-key="${place.record}"]`)
      if (!row) return null
    } else if (place.table != null && place.table !== tableId || place.view != null && place.view !== viewId) return null
    const elements = place.field == null ? [row] : Array.from(row.querySelectorAll<HTMLElement>(`[data-live-field="${place.field}"]`))
    if (!elements.length && place.record != null) elements.push(row)
    const base = root.getBoundingClientRect()
    return elements.flatMap(el => {
      const input = el.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea')
      const box = (input ?? el).getBoundingClientRect()
      const area = {x:box.x-base.x, y:box.y-base.y, width:box.width, height:box.height}
      if (!pos) return [area]
      const start = typeof target !== 'string' && 'anchor' in target ? target.anchor.offset : pos.offset
      return textRect(area,input?.value ?? el.textContent ?? '',start,pos.offset)
    })
  }
  return <div ref={surface} data-table-peer-surface="" className={recordId == null ? 'table-record-surface' : 'relative'}>
    {children}<CollaborationOverlay locate={locate} />
  </div>
}
