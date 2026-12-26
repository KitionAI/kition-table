/**
 * The grid brought up to date after a write, without arranging it again: the
 * engine moves only the records the write touched (`gridSync`, kition-table-arrange's
 * relocation). When the arrangement's axis changed (a record moved, appeared or left the view),
 * the view takes the new layout; when it did not, only the cached bands that show a written
 * record go stale: they stay drawn until their new lists arrive, and the rest of the cache stays.
 *
 * A write to the view's columns (a width, the frozen count, the columns' order) lays the view out
 * again (`GridView.reopen`): it changes every band.
 */
import type { Axes } from './axes'
import { type BandKey, Layer } from './displayList'
import type { EngineSource } from './engineSource'
import type { GridGroup, GridView } from './gridView'
import type { GridRows } from './rows'

/**
 * What a write changed: the cells of some records (`records`, their ids; null when it does not
 * say which, as for an undo), or the view's columns (`layout`).
 */
export type Written = { kind: 'cells'; records: number[] | null } | { kind: 'layout' }

/** How the view followed a write: laid out again, a new axis, or only stale bands. */
export type Synced = 'layout' | 'axes' | 'bands'

/**
 * Which band keys show one of the records `ids` (every band of rows when `ids` is null): the
 * bands of rows (body, frozen, row heads) whose run of `bandRows` rows holds one of them. The
 * header strips show no record.
 */
export function showsRecords(rows: GridRows, bandRows: number, ids: ReadonlySet<number> | null): (key: BandKey) => boolean {
  const held = new Map<number, boolean>()
  const holds = (rowBand: number) => {
    let answer = held.get(rowBand)
    if (answer === undefined) {
      answer = false
      const last = Math.min(rows.count, (rowBand + 1) * bandRows)
      for (let row = rowBand * bandRows; row < last && !answer; row += 1) {
        const id = rows.recordId(row)
        answer = id != null && (ids?.has(id) ?? false)
      }
      held.set(rowBand, answer)
    }
    return answer
  }
  return (key) => key.layer !== Layer.Header && key.layer !== Layer.HeaderFrozen && (ids === null || holds(key.rowBand))
}

/** A layout of the grid: its axes, and what its rows are. */
export type Layout = { axes: Axes; rows?: GridRows; groups?: GridGroup[] }

/** What a row of a layout shows: a record or a group by its id, an add row by the record above it. */
export function shownRow({ rows, groups }: Pick<Layout, 'rows' | 'groups'>, row: number): number | string | null {
  const group = rows?.groupIndex(row)
  return group == null ? (rows?.recordId(row) ?? rows?.appendAnchor(row) ?? null) : (groups?.[group]?.id ?? null)
}

/**
 * Which bands show the same rows and columns at the same place in `after` as in `before`: their
 * lists still say what is where, so a press finds the menu, the checkbox or the link a person sees
 * while the new lists are on their way. No band when a column moved; the header strips have no rows.
 */
export function unmovedBands(before: Layout, after: Layout): (key: BandKey) => boolean {
  const [a, b] = [before.axes, after.axes]
  const same =
    a.headerHeight === b.headerHeight &&
    a.rowHeadWidth === b.rowHeadWidth &&
    a.bandRows === b.bandRows &&
    a.bandWidth === b.bandWidth &&
    a.columns.length === b.columns.length &&
    a.columns.every((column, index) => {
      const other = b.columns[index]
      return column.fieldId === other.fieldId && column.x === other.x && column.width === other.width && column.frozen === other.frozen
    })
  if (!same) return () => false
  const held = new Map<number, boolean>()
  const holds = (rowBand: number) => {
    let answer = held.get(rowBand)
    if (answer === undefined) {
      answer = true
      for (let row = rowBand * a.bandRows; row < (rowBand + 1) * a.bandRows && answer; row += 1) {
        answer =
          before.rows?.kind(row) === after.rows?.kind(row) && shownRow(before, row) === shownRow(after, row) && a.rowTop(row) === b.rowTop(row) && a.rowHeight(row) === b.rowHeight(row)
      }
      held.set(rowBand, answer)
    }
    return answer
  }
  return (key) => key.layer === Layer.Header || key.layer === Layer.HeaderFrozen || holds(key.rowBand)
}

/** Brings `view` (showing `source`) up to date after a write that changed `written`. */
export async function syncAfterWrite(view: GridView, source: EngineSource, written: Written): Promise<Synced> {
  if (written.kind === 'layout') {
    await view.reopen()
    return 'layout'
  }
  const opened = await source.sync()
  if (opened) {
    view.setAxes(opened)
    return 'axes'
  }
  const axes = view.currentAxes
  const rows = view.opened?.rows
  if (!axes || !rows) {
    await view.reopen()
    return 'layout'
  }
  view.cache.markStale(showsRecords(rows, axes.bandRows, written.records ? new Set(written.records) : null))
  view.invalidate()
  return 'bands'
}
