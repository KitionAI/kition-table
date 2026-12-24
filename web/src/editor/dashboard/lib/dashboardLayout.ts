import type { Layout } from 'react-grid-layout/legacy'

import type { DashboardLayoutItem } from '../../types/dataDocument'

/** The columns of the wide grid a dashboard's places are counted in. */
export const DASHBOARD_COLUMNS = 12
/** The size of a widget whose stored place gives none the grid can draw. */
const DEFAULT_SIZE = { width: 4, height: 3 }

/** `value` as a whole number of cells from `least`, or `fallback`: the grid never settles on a size that is no number. */
function cells(value: unknown, least: number, fallback: number) {
  return typeof value === 'number' && Number.isFinite(value) ? Math.max(least, Math.round(value)) : fallback
}

const optionalCells = (value: unknown) => (value == null ? undefined : cells(value, 1, 1))

/** A widget's place on the wide grid. */
export function toGridItem(item: DashboardLayoutItem) {
  return {
    i: item.widgetId,
    x: cells(item.x, 0, 0),
    y: cells(item.y, 0, 0),
    w: Math.min(DASHBOARD_COLUMNS, cells(item.width, 1, DEFAULT_SIZE.width)),
    h: cells(item.height, 1, DEFAULT_SIZE.height),
    minW: optionalCells(item.minWidth),
    minH: optionalCells(item.minHeight),
  }
}

export function toGridLayout(layout: DashboardLayoutItem[]): Layout {
  return layout.map(toGridItem)
}

/** The widgets one under another, for a narrow window. */
export function toSingleColumnLayout(layout: DashboardLayoutItem[]): Layout {
  let nextY = 0
  return layout.map((item) => {
    const { i, h, minH } = toGridItem(item)
    const next = { i, x: 0, y: nextY, w: 1, h, minW: 1, minH }
    nextY += h
    return next
  })
}
