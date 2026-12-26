import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { DataDashboardWidget, DataField, DataRecord } from '../../types/dataDocument'
import { executeDashboardWidgetQuery } from '../lib/dashboardQuery'
import { DashboardWidgetCard } from './DashboardWidgetCard'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root | null = null

afterEach(() => {
  act(() => root?.unmount())
  root = null
  document.body.replaceChildren()
  vi.unstubAllEnvs()
})

describe('DashboardWidgetCard', () => {
  // Case regressions/issue-search-shown-date.
  it("shows a table widget's dates as the grid does", () => {
    vi.stubEnv('TZ', 'Asia/Shanghai')
    const fields = [
      { name: 'title', title: 'Title', kind: 'text' },
      { name: 'at', title: 'At', kind: 'datetime', options: { dateFormat: 'yearMonthDayTimeDash' } },
    ] as DataField[]
    const records = [{ id: 1, values: { title: 'Night', at: '2026-12-25T23:00:00Z' } }] as unknown as DataRecord[]
    const widget: DataDashboardWidget = { id: 'days', title: 'Days', kind: 'table', query: { aggregation: 'count', columns: ['title', 'at'] } }
    const container = document.body.appendChild(document.createElement('div'))
    act(() => {
      root = createRoot(container)
      root.render(<DashboardWidgetCard editing={false} result={executeDashboardWidgetQuery(widget, records, fields)} widget={widget} />)
    })
    expect([...container.querySelectorAll('td')].map((cell) => cell.textContent)).toEqual(['Night', '2026-12-26 07:00'])
  })
})
