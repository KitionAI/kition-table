// What a press on the grid writes when somebody else changes the table around it, over the built
// engine (public/engine: `pnpm engine` first) (case regressions/issue-grid-click-during-edit). The
// lists a person presses on are put here as the engine drew them before the change, which is what
// the grid shows until the new ones come; the writes are the engine's, and what a cell holds is
// read back from it.
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { createWorkerTableDataSource, type TableEngineAccess } from './dataSource'
import type { AxesInput } from './editor/table/canvas/axes'
import { type BandKey, type DisplayList, type Hit, Layer } from './editor/table/canvas/displayList'
import { editorData } from './editor/table/canvas/editorData'
import { AI_BUTTON, AI_BUTTON_INSET, GridEditing } from './editor/table/canvas/gridEditing'
import { type GridOpened, type GridSource, GridView } from './editor/table/canvas/gridView'
import { HitKind } from './editor/table/canvas/hitTest'
import { GridInteraction } from './editor/table/canvas/interaction'
import { overlayList } from './editor/table/canvas/overlay'
import { GridRows, RowKind } from './editor/table/canvas/rows'
import type { DataField } from './editor/types/dataDocument'

type Doc = { execute(command: string, params: string): string; readonly revision: bigint | number; free(): void }
type DocClass = { create(name: string, width: number, height: number): Doc }

const engine = path.resolve(__dirname, '..', 'public', 'engine')
let TableDocument: DocClass

beforeAll(async () => {
  const sdk = await import(/* @vite-ignore */ pathToFileURL(path.join(engine, 'kition_table_kit.js')).href)
  await sdk.default({ module_or_path: fs.readFileSync(path.join(engine, 'kition_table_kit_bg.wasm')) })
  TableDocument = sdk.TableDocument
})

const TABLE = 1
const HEAD = 48
const WIDTH = 160
const ROW = 40
const HEADER = 32

let doc: Doc
/** The table's fields as the page holds them: read again only by `follow`. */
let fields: DataField[]
let view: GridView
let grid: GridInteraction
let editing: GridEditing
let epoch = 0

const answer = <T,>(method: string, params: Record<string, unknown>) => (JSON.parse(doc.execute(method, JSON.stringify(params))) as { result: T }).result
const call = <T,>(method: string, params: Record<string, unknown>) => answer<T>(method, { tableId: TABLE, ...params })
const readFields = () => answer<{ tables: Array<{ fields: DataField[] }> }>('file.get', {}).tables[0].fields.sort((a, b) => a.order - b.order)
const items = () => call<{ items: Array<{ id: number; values: Record<string, unknown> }> }>('record.list', { limit: 100 }).items
const holds = (name: string) => items().map((record) => record.values[name] ?? null)
const fieldId = (name: string) => fields.find((field) => field.name === name)!.id
const set = (recordId: number, values: Record<string, unknown>) => call('record.set', { recordId, values })

/** The table as it is now, laid out in rows of `ROW` px and columns of `WIDTH`, the row heads first. */
function layout(ids = items().map((record) => record.id)): GridOpened {
  epoch += 1
  const columns: AxesInput['columns'] = fields.map((field, index) => ({ x: HEAD + index * WIDTH, width: WIDTH, frozen: false, fieldId: field.id }))
  return {
    axes: { epoch, rowRuns: [[ROW, ids.length], [32, 1]], columns: [...columns, { x: HEAD + fields.length * WIDTH, width: 100, frozen: false, fieldId: null }], headerHeight: HEADER, rowHeadWidth: HEAD, bandRows: 32, bandWidth: 2048 },
    skeleton: { background: '#fff', line: '#eee' },
    rows: GridRows.of(epoch, [...ids.map((id): [RowKind, number] => [RowKind.Record, id]), [RowKind.Append, ids.at(-1) ?? -1]]),
    groups: [],
  }
}

const list = (layer: Layer, hits: Hit[]): DisplayList => {
  const key: BandKey = { layer, colBand: 0, rowBand: 0 }
  return { ...overlayList([], []), header: { flags: 0, epoch, theme: 0, resources: 0, key, x: 0, y: 0, width: 0, height: 0 }, hits }
}
const left = (name: string) => HEAD + fields.findIndex((field) => field.name === name) * WIDTH
const top = (row: number) => HEADER + row * ROW

/** The hit records of the checkboxes and ratings the table holds now, as the engine lays them out. */
function drawn(): Hit[] {
  const at = (name: string) => fields.findIndex((field) => field.name === name)
  return items().flatMap((record, row) => {
    const box = { row, y: top(row) + 10, w: 20, h: 20 }
    const rating = Number(record.values.stars ?? 0)
    return [
      { ...box, kind: HitKind.Checkbox, part: record.values.done === true ? 1 : 0, index: 0, col: at('done'), x: left('done') + 70 },
      ...Array.from({ length: 5 }, (_, index) => ({ ...box, kind: HitKind.Rating, part: rating, index, col: at('stars'), x: left('stars') + 20 + index * 20 })),
    ]
  })
}

/** Lays the table out as it is, its lists here. */
function show() {
  view.setAxes(layout())
  view.cache.put(list(Layer.Body, drawn()))
}

/** The page after somebody else's change: its fields read, the table laid out anew, its lists still to come. */
function follow() {
  fields = readFields()
  view.setAxes(layout())
}

const pointer = (type: string, x: number, y: number) => view.scroller.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, bubbles: true }))
const settle = async () => {
  await new Promise((done) => setTimeout(done, 0))
  await vi.waitFor(() => expect(editing.busy).toBe(0))
  await new Promise((done) => setTimeout(done, 0))
}
const click = async (x: number, y: number) => {
  pointer('pointerdown', x, y)
  pointer('pointerup', x, y)
  await settle()
}
const box = (row: number): [number, number] => [left('done') + 80, top(row) + 20]
const star = (row: number, count: number): [number, number] => [left('stars') + 20 + (count - 1) * 20 + 10, top(row) + 20]
const regenerate = (row: number): [number, number] => [left('summary') + WIDTH - AI_BUTTON_INSET - AI_BUTTON / 2, top(row) + AI_BUTTON_INSET + AI_BUTTON / 2]

let A: number
let B: number

beforeEach(async () => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null)
  doc = TableDocument.create('Tasks.ktable', 0, 0)
  for (const [name, kind] of [['done', 'checkbox'], ['stars', 'rating'], ['summary', 'text']]) call('field.add', { name, title: name, kind })
  A = call<{ id: number }>('record.add', { values: { title: 'A', done: false, stars: 2, summary: 'of A' } }).id
  B = call<{ id: number }>('record.add', { values: { title: 'B', done: false, stars: 5, summary: 'of B' } }).id
  fields = readFields()

  const access: TableEngineAccess = {
    run: async (command, params) => doc.execute(command, JSON.stringify(params)),
    invoke: async <T,>(name: string, ...args: unknown[]) => (doc as unknown as Record<string, (...args: unknown[]) => T>)[name]!.apply(doc, args),
    revision: () => Number(doc.revision),
  }
  const dataSource = createWorkerTableDataSource(access, 'Tasks.ktable')
  const data = editorData({ dataSource, documentId: 0, tableId: TABLE, viewId: 1, fields: () => fields, setFrozen: () => {} })
  editing = new GridEditing(
    { ...data, field: (id) => { const field = data.field(id); return field?.name === 'summary' ? { ...field, aiConfig: { enabled: true } as DataField['aiConfig'] } : field } },
    {
      // What the page does: it writes the answer into the cell without asking (`useTableRecordActions`).
      onRegenerate: ({ recordId, fieldId: id }) => void set(recordId, { [fields.find((field) => field.id === id)!.name]: 'generated' }),
      onWritten: () => {},
      onError: (error) => { throw error },
    },
  )
  // The engine's new lists never come by themselves: the test puts them.
  const source: GridSource = { open: () => new Promise(() => {}), bands: () => new Promise(() => {}) }
  view = new GridView(document.body.appendChild(document.createElement('div')), source, { fontAddress: async (file) => file })
  Object.defineProperty(view.scroller, 'clientWidth', { value: 1200 })
  Object.defineProperty(view.scroller, 'clientHeight', { value: 600 })
  grid = new GridInteraction(view, editing.gridHandlers)
  editing.attach(grid)
  show()
})

afterEach(() => {
  editing.destroy()
  grid.destroy()
  view.destroy()
  document.body.replaceChildren()
  vi.restoreAllMocks()
  doc.free()
})

describe('a press on what the grid still shows of a table somebody else changed', () => {
  it('writes what it shows it writes', async () => {
    await click(...box(0))
    await click(...star(1, 3))
    expect([holds('done'), holds('stars')]).toEqual([[true, false], [2, 3]])
    show()
    // The box ticked is unticked, and the last star lit clears the rating.
    await click(...box(0))
    await click(...star(0, 2))
    expect([holds('done'), holds('stars')]).toEqual([[false, false], [null, 3]])
  })

  it('leaves a field alone that is another kind now', async () => {
    call('field.set', { fieldId: fieldId('stars'), kind: 'number' })
    call('field.set', { fieldId: fieldId('done'), kind: 'text' })
    set(A, { stars: 500, done: 'yes' })
    follow()
    await click(...star(0, 1))
    await click(...box(0))
    expect([holds('stars')[0], holds('done')[0]]).toEqual([500, 'yes'])
  })

  it('leaves it alone also while the page does not know yet', async () => {
    call('field.set', { fieldId: fieldId('stars'), kind: 'number' })
    set(A, { stars: 500 })
    await click(...star(0, 1))
    expect(holds('stars')[0]).toBe(500)
  })

  it('does not take back a tick or a rating somebody else gave a moment before', async () => {
    set(A, { done: true, stars: 4 })
    follow()
    await click(...box(0))
    await click(...star(0, 4))
    expect([holds('done')[0], holds('stars')[0]]).toEqual([true, 4])
    // Once it shows them, it does.
    show()
    await click(...box(0))
    await click(...star(0, 4))
    expect([holds('done')[0], holds('stars')[0]]).toEqual([false, null])
  })

  it('leaves alone the field that took the place of another, as wide', async () => {
    const order = fields.map((field) => field.name)
    pointer('pointerdown', ...box(0))
    fields = [...fields]
    const [at, to] = [order.indexOf('done'), order.indexOf('summary')]
    ;[fields[at], fields[to]] = [fields[to], fields[at]]
    view.setAxes(layout())
    view.cache.put(list(Layer.Body, drawn()))
    pointer('pointerup', HEAD + at * WIDTH + 80, top(0) + 20)
    await settle()
    expect([holds('done'), holds('summary')]).toEqual([[false, false], ['of A', 'of B']])
  })
})

describe('a press of a part another feature handles', () => {
  it('generates the cell it was on, never the one that came under it', async () => {
    pointer('pointerdown', ...regenerate(1))
    // The rows change places: record A comes under the pointer.
    view.setAxes(layout([B, A]))
    pointer('pointerup', ...regenerate(1))
    await settle()
    expect(holds('summary')).toEqual(['of A', 'of B'])
    show()
    await click(...regenerate(1))
    expect(holds('summary')).toEqual(['of A', 'generated'])
  })
})

describe('a drag across a change', () => {
  const titles = () => holds('title')
  /** Drags from one point to another; `between` happens before the release. */
  const drag = async (from: [number, number], to: [number, number], between: () => void = () => {}) => {
    pointer('pointerdown', ...from)
    pointer('pointermove', ...to)
    between()
    pointer('pointerup', ...to)
    await settle()
  }
  /** Somebody else's record comes before the others in this view. */
  const comesFirst = () => {
    const id = call<{ id: number }>('record.add', { values: { title: 'N', done: false, stars: 1, summary: 'of N' } }).id
    view.setAxes(layout([id, A, B]))
  }

  it('moves the row it took, and no other that came in its place', async () => {
    const handle: Hit = { kind: HitKind.DragHandle, part: 0, index: 0, col: -1, row: 0, x: 0, y: top(0) + 10, w: 20, h: 20 }
    const heads = () => view.cache.put(list(Layer.RowHead, [handle]))
    heads()
    await drag([10, top(0) + 20], [10, top(1) + 20], comesFirst)
    expect(titles()).toEqual(['A', 'B', 'N'])
    view.setAxes(layout())
    heads()
    await drag([10, top(0) + 20], [10, top(1) + 20])
    expect(titles()).toEqual(['B', 'A', 'N'])
  })

  it('fills down from the cell it started at, and from no other that came in its place', async () => {
    const corner: [number, number] = [left('stars') + WIDTH, top(1)]
    await click(left('stars') + 5, top(0) + 20)
    await drag(corner, [left('stars') + 5, top(1) + 20], comesFirst)
    expect(holds('stars')).toEqual([2, 5, 1])
    show()
    await click(left('stars') + 5, top(0) + 20)
    await drag(corner, [left('stars') + 5, top(1) + 20])
    expect(holds('stars')).toEqual([2, 2, 1])
  })

  it('moves the column it took, and no other that came in its place', async () => {
    const names = () => readFields().map((field) => field.name)
    const before = names()
    const [from, next, to] = [before.indexOf('done'), before.indexOf('stars'), before.indexOf('summary')]
    const at = (index: number): [number, number] => [HEAD + index * WIDTH + 100, 16]
    await drag(at(from), at(to), () => {
      const other = [...fields]
      ;[other[from], other[next]] = [other[next], other[from]]
      fields = other
      view.setAxes(layout())
    })
    expect(names()).toEqual(before)
    fields = readFields()
    show()
    await drag(at(from), at(to))
    expect(names().indexOf('done')).toBe(to)
  })

  // regressions/issue-width-drag-column-deleted: the engine knows of the deletion, the page not yet.
  it('drags no column and no row that is gone when it ends', async () => {
    const names = () => readFields().map((field) => field.name)
    const at = (name: string): [number, number] => [left(name) + 100, 16]
    const edge: Hit = { kind: HitKind.ColumnEdge, part: 0, index: 0, col: fields.findIndex((field) => field.name === 'stars'), row: -1, x: left('stars') + WIDTH - 5, y: 0, w: 5, h: HEADER }
    view.cache.put(list(Layer.Header, [edge]))
    const widths = vi.spyOn(editing.data, 'patchFieldWidth')
    const from: [number, number] = [left('stars') + WIDTH - 3, 16]
    await drag(from, [from[0] + 60, 16])
    expect(widths).toHaveBeenCalledTimes(1)
    const [stars, done] = [fieldId('stars'), fieldId('done')]
    await drag(from, [from[0] + 90, 16], () => call('field.delete', { fieldId: stars }))
    expect(widths).toHaveBeenCalledTimes(1)
    await drag(at('done'), at('summary'), () => call('field.delete', { fieldId: done }))
    expect(names().filter((name) => ['done', 'stars', 'summary'].includes(name))).toEqual(['summary'])

    // The row it would come before is gone: it stays, and does not go to the end.
    const C = call<{ id: number }>('record.add', { values: { title: 'C' } }).id
    const D = call<{ id: number }>('record.add', { values: { title: 'D' } }).id
    follow()
    const handle: Hit = { kind: HitKind.DragHandle, part: 0, index: 0, col: -1, row: 0, x: 0, y: top(0) + 10, w: 20, h: 20 }
    view.cache.put(list(Layer.RowHead, [handle]))
    await drag([10, top(0) + 20], [10, top(1) + 30], () => call('record.delete', { recordId: C }))
    expect(titles()).toEqual(['A', 'B', 'D'])
    expect(items().at(-1)?.id).toBe(D)
  })
})
