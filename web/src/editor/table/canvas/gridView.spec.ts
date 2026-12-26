// The grid while a new layout's bands are on their way: another person's or an agent's edit
// arranges the view again, and what a person presses meanwhile is what they see (case
// regressions/issue-grid-click-during-edit).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AxesInput } from './axes'
import { type BandKey, type DisplayList, type Hit, Layer } from './displayList'
import { type GridOpened, type GridSource, GridView } from './gridView'
import { HitKind } from './hitTest'
import { GridInteraction } from './interaction'
import { overlayList } from './overlay'
import { GridRows, RowKind } from './rows'

const COLUMNS: AxesInput['columns'] = [
  { x: 48, width: 200, frozen: true, fieldId: 11 },
  { x: 248, width: 150, frozen: false, fieldId: 12 },
  { x: 398, width: 100, frozen: false, fieldId: null },
]

/** A layout of `records` in rows of 40 px, in bands of two rows, and the add row. */
function layout(epoch: number, records: number[], columns = COLUMNS): GridOpened {
  return {
    axes: { epoch, rowRuns: [[40, records.length], [32, 1]], columns, headerHeight: 32, rowHeadWidth: 48, bandRows: 2, bandWidth: 2048 },
    skeleton: { background: '#fff', line: '#eee' },
    rows: GridRows.of(epoch, [...records.map((id): [RowKind, number] => [RowKind.Record, id]), [RowKind.Append, records.at(-1) ?? -1]]),
    groups: [],
  }
}

const HEADER: BandKey = { layer: Layer.Header, colBand: 0, rowBand: 0 }
const body = (rowBand: number): BandKey => ({ layer: Layer.Body, colBand: 0, rowBand })

const list = (epoch: number, key: BandKey, hits: Hit[]): DisplayList => ({
  ...overlayList([], []),
  header: { flags: 0, epoch, theme: 0, resources: 0, key, x: 0, y: 0, width: 0, height: 0 },
  hits,
})
const caret: Hit = { kind: HitKind.ColumnMenu, part: 0, index: 0, col: 1, row: -1, x: 378, y: 10, w: 12, h: 12 }
const checkbox = (row: number): Hit => ({ kind: HitKind.Checkbox, part: 0, index: 0, col: 1, row, x: 310, y: 32 + row * 40 + 10, w: 20, h: 20 })

let view: GridView
let grid: GridInteraction
let done: string[]

beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null)
  const host = document.body.appendChild(document.createElement('div'))
  // The engine's answers never come: the test puts the lists.
  const source: GridSource = { open: () => new Promise(() => {}), bands: () => new Promise(() => {}) }
  view = new GridView(host, source, { fontAddress: async (path) => path })
  Object.defineProperty(view.scroller, 'clientWidth', { value: 600 })
  Object.defineProperty(view.scroller, 'clientHeight', { value: 400 })
  done = []
  grid = new GridInteraction(view, {
    onColumnMenu: ({ fieldId }) => done.push(`menu of ${fieldId}`),
    onCellPart: (hit) => done.push(`checkbox of ${grid.rows?.recordId(hit.row)}`),
    onToggleGroup: ({ groupId }) => done.push(`group ${groupId}`),
    onAppendRecord: ({ anchorRecordId }) => done.push(`record after ${anchorRecordId}`),
  })
  view.setAxes(layout(1, [101, 102, 103, 104]))
  view.cache.put(list(1, HEADER, [caret]))
  view.cache.put(list(1, body(0), [checkbox(0), checkbox(1)]))
  view.cache.put(list(1, body(1), [checkbox(2), checkbox(3)]))
})

afterEach(() => {
  grid.destroy()
  view.destroy()
  document.body.replaceChildren()
  vi.restoreAllMocks()
})

const pointer = (type: string, x: number, y: number) => view.scroller.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, bubbles: true }))
const click = (x: number, y: number) => {
  pointer('pointerdown', x, y)
  pointer('pointerup', x, y)
}

describe('a press while the bands of a new layout are on their way', () => {
  it("opens a column's menu and ticks a checkbox after somebody else added a record", () => {
    view.setAxes(layout(2, [101, 102, 103, 104, 105]))
    click(384, 16)
    click(320, 32 + 2 * 40 + 20)
    expect(done).toEqual(['menu of 12', 'checkbox of 103'])
    // The old lists are asked for again.
    expect(view.cache.has(HEADER)).toBe(false)
    expect(view.complete()).toBe(false)
  })

  it('keeps a press released after the new layout came', () => {
    pointer('pointerdown', 384, 16)
    view.setAxes(layout(2, [101, 102, 103, 104, 105]))
    pointer('pointerup', 384, 16)
    expect(done).toEqual(['menu of 12'])
  })

  it('takes no press for a record that is not there any more', () => {
    // Record 100 came first: every row below moved, and its band is drawn anew.
    view.setAxes(layout(2, [100, 101, 102, 103, 104]))
    click(320, 32 + 20)
    expect(done).toEqual([])
    expect(view.cache.drawn(body(0))).toBeUndefined()
    // The header did not move.
    click(384, 16)
    expect(done).toEqual(['menu of 12'])
  })

  it('leaves alone the record that came under a press before its release', () => {
    pointer('pointerdown', 320, 32 + 20)
    view.setAxes(layout(2, [100, 101, 102, 103, 104]))
    view.cache.put(list(2, body(0), [checkbox(0), checkbox(1)]))
    pointer('pointerup', 320, 32 + 20)
    expect(done).toEqual([])
    click(320, 32 + 20)
    expect(done).toEqual(['checkbox of 100'])
  })

  it('leaves alone the group or the add row that came under a press before its release', () => {
    // A group of record 101 and its add row, by the group's id and the record.
    const grouped = (epoch: number, id: string, record: number): GridOpened => ({
      ...layout(epoch, [101, 102]),
      rows: GridRows.of(epoch, [[RowKind.Group, 0], [RowKind.Record, record], [RowKind.Append, record]]),
      groups: [{ id, depth: 0, collapsed: false }],
    })
    const arrow: Hit = { kind: HitKind.GroupToggle, part: 0, index: 0, col: -1, row: 0, x: 14, y: 42, w: 20, h: 20 }
    const shows = (epoch: number, id: string, record: number) => {
      view.setAxes(grouped(epoch, id, record))
      view.cache.put(list(epoch, { layer: Layer.RowHead, colBand: 0, rowBand: 0 }, [arrow]))
    }
    const add: [number, number] = [300, 32 + 2 * 40 + 10]
    shows(2, 'Lead', 101)
    pointer('pointerdown', 20, 50)
    shows(3, 'Won', 101)
    pointer('pointerup', 20, 50)
    pointer('pointerdown', ...add)
    shows(4, 'Won', 102)
    pointer('pointerup', ...add)
    expect(done).toEqual([])
    click(20, 50)
    click(...add)
    expect(done).toEqual(['group Won', 'record after 102'])
  })

  it('keeps what did not move of the same arrangement drawn otherwise, and nothing when a column moved', () => {
    view.setAxes(layout(1, [101, 102, 103, 104]), true)
    expect([HEADER, body(0), body(1)].map((key) => [view.cache.has(key), view.cache.drawn(key) !== undefined])).toEqual([[false, true], [false, true], [false, true]])
    view.setAxes(layout(1, [101, 102, 103, 104], COLUMNS.map((column, index) => (index === 0 ? { ...column, width: 210 } : { ...column, x: column.x + 10 }))), true)
    expect(view.cache.count).toBe(0)
  })

  it('draws nothing in the colours of another theme', () => {
    view.setAxes({ ...layout(1, [101, 102, 103, 104]), skeleton: { background: '#111', line: '#333' } }, true)
    expect(view.cache.count).toBe(0)
  })
})
