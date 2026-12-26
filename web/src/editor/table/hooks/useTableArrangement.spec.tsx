// Case regressions/issue-date-filter-day.
import { act, createElement, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { timeZoneChanges } from '../canvas/timeZone'
import type { GridAxis } from '../lib/gridAxis'
import { TableDataSourceProvider, type GridOpenParams, type TableDataSource } from '../ports/TableDataSource'

import { useTableArrangement } from './useTableArrangement'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

const NONE: ReadonlySet<string> = new Set()

function Harness(): ReactNode {
  useTableArrangement({ tableId: 3, viewId: 7, config: { filterTree: null }, query: '', collapsedGroupIds: NONE, revision: 0 })
  return null
}

describe('useTableArrangement', () => {
  let root: Root
  let container: HTMLDivElement

  beforeEach(() => {
    container = document.createElement('div')
    document.body.append(container)
    root = createRoot(container)
  })

  afterEach(() => {
    act(() => root.unmount())
    container.remove()
  })

  it('arranges a view in the time zone the page shows dates in, so a filter by day finds what it shows', async () => {
    const open = vi.fn<(params: GridOpenParams) => Promise<GridAxis>>(() => new Promise(() => {}))
    const source = { grid: { open, sync: () => new Promise(() => {}), subscribe: () => () => {} } } as unknown as TableDataSource
    await act(async () => {
      root.render(createElement(TableDataSourceProvider, { value: source }, createElement(Harness)))
    })
    expect(open).toHaveBeenCalledTimes(1)
    const { zone } = open.mock.calls[0][0]
    // The zone the grid is laid out with (`TableEditorGridView`), which has an offset for every instant.
    expect(zone).toEqual(timeZoneChanges())
    const instant = Date.UTC(2026, 5, 13, 18, 30)
    expect(zone.filter(([from]) => from <= instant).at(-1)?.[1]).toBe(-new Date(instant).getTimezoneOffset())
  })
})
