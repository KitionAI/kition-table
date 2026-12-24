import { describe, expect, it } from 'vitest'

import type { DashboardLayoutItem } from '../../types/dataDocument'
import { toGridLayout, toSingleColumnLayout } from './dashboardLayout'

const place = (item: Record<string, unknown>) => item as unknown as DashboardLayoutItem

describe('a dashboard’s stored places on the grid', () => {
  it('keeps the places the document gives', () => {
    expect(toGridLayout([{ widgetId: 'open', x: 4, y: 2, width: 8, height: 5, minWidth: 5, minHeight: 4 }])).toEqual([
      { i: 'open', x: 4, y: 2, w: 8, h: 5, minW: 5, minH: 4 },
    ])
    expect(
      toSingleColumnLayout([
        { widgetId: 'open', x: 0, y: 0, width: 4, height: 2 },
        { widgetId: 'won', x: 4, y: 0, width: 4, height: 6, minHeight: 3 },
      ]),
    ).toEqual([
      { i: 'open', x: 0, y: 0, w: 1, h: 2, minW: 1, minH: undefined },
      { i: 'won', x: 0, y: 2, w: 1, h: 6, minW: 1, minH: 3 },
    ])
  })

  it('draws a widget whose place gives no size at the default size, never at one that is no number (issue-dashboard-size-missing)', () => {
    const stored = [
      place({ widgetId: 'other-names', x: 0, y: 0, w: 4, h: 2 }),
      place({ widgetId: 'nothing' }),
      place({ widgetId: 'not-numbers', x: Number.NaN, y: Number.POSITIVE_INFINITY, width: '4', height: null, minWidth: 'wide' }),
      place({ widgetId: 'too-small', x: -3, y: -1, width: 0, height: -2 }),
      place({ widgetId: 'too-wide', x: 0, y: 0, width: 400, height: 2 }),
    ]
    for (const layout of [toGridLayout(stored), toSingleColumnLayout(stored)]) {
      for (const { i, x, y, w, h, minW, minH } of layout) {
        for (const value of [x, y, w, h, minW ?? 1, minH ?? 1]) expect(Number.isFinite(value), i).toBe(true)
        expect([x >= 0, y >= 0, w >= 1, h >= 1, w <= 12], i).toEqual([true, true, true, true, true])
      }
    }
    expect(toGridLayout(stored).slice(0, 2)).toEqual([
      { i: 'other-names', x: 0, y: 0, w: 4, h: 3, minW: undefined, minH: undefined },
      { i: 'nothing', x: 0, y: 0, w: 4, h: 3, minW: undefined, minH: undefined },
    ])
  })
})
