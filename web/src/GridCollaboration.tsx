import { useCallback, useEffect, useState } from 'react'
import { CollaborationOverlay, useHistoryAuthors, useLeases, usePresence, type CollaborationLocate, type KitPresence, type KitPresenceCaret, type PresenceRect } from '@kition/base/editor'
import { PRESENCE_SELECTION_LIMIT } from '@kition/base/protocol'
import { cellObject, scopeOf, type LocalPlace, type TableCollaboration } from './collaboration'
import type { GridInteraction } from './editor/table/canvas/interaction'
import type { GridEditing } from './editor/table/canvas/gridEditing'
import { coveredCells } from './editor/table/canvas/editOps'

type Props = { session: TableCollaboration; tableId: number; viewId: number; grid: GridInteraction; editing: GridEditing }

// Resolve text offsets against the browser's line wrapping and font metrics.
export function textRect(area: PresenceRect, value: string, start: number, end: number): PresenceRect[] {
  const mirror = document.createElement('div')
  Object.assign(mirror.style, {position:'fixed', left:'0', top:'0', visibility:'hidden', width:area.width + 'px', boxSizing:'border-box', padding:'0 10px', textAlign:'center', font:'13px/20px Inter, sans-serif', whiteSpace:'pre-wrap', overflowWrap:'anywhere'})
  const text = document.createTextNode(value + '\u200b')
  mirror.append(text)
  document.body.append(mirror)
  try {
    const scalars = Array.from(value)
    const offset = (i: number) => scalars.slice(0, Math.max(0, i)).join('').length
    const range = document.createRange()
    range.setStart(text,offset(Math.min(start,end)))
    range.setEnd(text,offset(Math.max(start,end)))
    const top = area.y + Math.max(0,(area.height - mirror.offsetHeight) / 2)
    return Array.from(range.getClientRects(), r => ({x:area.x + r.x, y:top + r.y, width:Math.max(2,r.width), height:r.height}))
  } finally { mirror.remove() }
}

function parts(key: string) {
  const scope = scopeOf(key)
  const id = scope?.type === 'object' ? scope.id : scope?.page ?? key
  if (scope?.page.startsWith('dashboard:')) return { object: scope.page.slice('dashboard:'.length) }
  const [kind, record, field] = id.split(':')
  if (kind === 'cell' || kind === 'field-cell' || kind === 'record-cell') return { record, field }
  return { object:id.startsWith('record-order:') || id.startsWith('field-order:') || id.startsWith('views:') ? record : id }
}

export function usePeerPlaces(session: TableCollaboration, tableId: number, geometry: number, editing?: GridEditing) {
  const { peers } = usePresence(session.host)
  const { leases } = useLeases()
  const authors = useHistoryAuthors(session.host.historyAuthors)
  const targets = new Set<string>()
  for (const peer of peers) {
    peer.selection.forEach(id => targets.add(id))
    for (const p of [peer.caret,peer.textRange?.anchor,peer.textRange?.focus]) if (p) targets.add(p.object)
  }
  leases.filter(l => !l.holder.self).forEach(l => targets.add(l.scope))
  authors.forEach(a => a.objects.forEach(id => targets.add(id)))
  const key = JSON.stringify([...targets].sort())
  const [places,setPlaces] = useState(new Map<string,LocalPlace & {text?:string}>())
  useEffect(() => {
    let current = true
    const keys: string[] = JSON.parse(key)
    if (keys.length) void (async () => {
      const objects = [...new Set(keys.flatMap(k => Object.values(parts(k))))]
      const ids = await session.ids({objects, tableId})
      const byId = new Map(ids.objects)
      const result = new Map<string,LocalPlace & {text?:string}>()
      for (const k of keys) {
        const p = parts(k)
        const place = p.object ? byId.get(p.object) : {record:byId.get(p.record)?.record, field:byId.get(p.field)?.field}
        if (k === '*') result.set(k,{table:tableId})
        else if (place && (p.object || (place.record != null && place.field != null))) result.set(k,place)
      }
      const rows = editing ? await editing.data.records([...new Set([...result.values()].flatMap(p => p.record == null ? [] : [p.record]))]) : []
      for (const p of result.values()) {
        const field = ids.fields.find(([id]) => id === p.field)
        const record = rows.find(r => r.id === p.record)
        if (field && record) p.text = String(record.values[field[2]] ?? '')
      }
      if (current) setPlaces(result)
    })().catch(() => {})
    return () => { current = false }
  },[key,session,tableId,editing,geometry])

  return places
}

export function GridCollaboration({ session, tableId, viewId, grid, editing }: Props) {
  const [local,setLocal] = useState<KitPresence>({selection:[]})
  usePresence(session.host,local)
  const [geometry,refresh] = useState(0)
  useEffect(() => {
    let generation = 0
    const input = editing.input
    const publish = async () => {
      const token = ++generation
      if (!session.host.init.capabilities.includes('presence') || document.activeElement?.closest('[data-table-peer-surface]')) return
      const axes = grid.view.currentAxes
      const rows = grid.rows
      const active = grid.active
      if (!rows || !axes) { setLocal({selection:[]}); return }
      const {recordIds,cols} = coveredCells(grid.selection,rows,grid.columnCount,
        grid.selection.kind === 'columns' ? 0 : PRESENCE_SELECTION_LIMIT)
      const ids = await session.ids({tableId,recordIds})
      if (token !== generation || !ids.table) return
      const record = active ? rows.recordId(active.row) : null
      const records = new Map(ids.records)
      const fields = new Map(ids.fields.map(([id,key]) => [id,key]))
      const selection = []
      if (grid.selection.kind === 'rows') selection.push(...records.values())
      else if (grid.selection.kind === 'columns') {
        for (const col of cols) {
          const field = fields.get(axes.columns[col]?.fieldId)
          if (field) selection.push(field)
        }
      } else {
        for (const id of recordIds) {
          for (const col of cols) {
            const field = fields.get(axes.columns[col]?.fieldId)
            if (field && records.has(id)) selection.push(cellObject(ids.table,records.get(id),field))
            if (selection.length === PRESENCE_SELECTION_LIMIT) break
          }
          if (selection.length === PRESENCE_SELECTION_LIMIT) break
        }
      }
      const field = active && fields.get(axes.columns[active.col]?.fieldId)
      const next: KitPresence = {selection}
      if (editing.editing && field && records.has(record)) {
        const object = cellObject(ids.table,records.get(record),field)
        const position = (at: number) => ({object,field:'text',offset:Array.from(input.value.slice(0,at)).length})
        const start = position(input.selectionStart)
        const end = position(input.selectionEnd)
        const backwards = input.selectionDirection === 'backward'
        next.caret = backwards ? start : end
        if (start.offset !== end.offset) next.textRange = {anchor:backwards ? end : start,focus:next.caret}
      }
      setLocal(next)
    }
    const update = () => { void publish().catch(() => {}) }
    const off = grid.onChange(update)
    const layout = grid.onGeometry(() => { refresh(n => n+1); update() })
    const observer = new MutationObserver(update)
    observer.observe(input,{attributes:true,attributeFilter:['style']})
    const events = ['input','select','focusin','focusout','compositionend','selectionchange']
    for (const event of events) document.addEventListener(event,update,true)
    update()
    return () => {
      generation++
      off(); layout(); observer.disconnect()
      for (const event of events) document.removeEventListener(event,update,true)
    }
  },[grid,editing,session,tableId])

  const places = usePeerPlaces(session, tableId, geometry, editing)
  const locate = useCallback<CollaborationLocate>(target => {
    const pos: KitPresenceCaret | null = typeof target === 'string' ? null : 'offset' in target ? target : target.focus
    const key = typeof target === 'string' ? target : pos.object
    const p = places.get(key)
    const axes = grid.view.currentAxes
    const rows = grid.rows
    if (!p || !axes || !rows) return null
    const {width,height} = grid.view.viewport
    if (p.dashboard != null) return null
    if (p.document) return {x:0,y:0,width,height}
    if (p.table != null || p.view != null)
      return p.table === tableId || p.view === viewId ? {x:0,y:0,width,height} : null
    const row = p.record == null ? rows.firstRecord : rows.rowOf(p.record)
    const col = p.field == null ? 0 : axes.columns.findIndex(c => c.fieldId === p.field)
    if (row < 0 || col < 0) return null
    const area = grid.cellScreenArea({row,col})
    if (!area) return null
    if (p.field == null) return {...area,x:0,width}
    if (p.record == null) return {...area,y:0,height}
    if (!pos) return area
    const start = typeof target !== 'string' && 'anchor' in target ? target.anchor.offset : pos.offset
    return textRect(area,p.text ?? '',start,pos.offset)
  },[places,geometry,grid,tableId,viewId])
  return <CollaborationOverlay locate={locate}/>
}
