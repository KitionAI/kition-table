import { afterEach, describe, expect, it, vi } from 'vitest'

import type { DataDashboardWidget, DataField, DataRecord } from '../../types/dataDocument'
import { executeDashboardWidgetQuery } from './dashboardQuery'

const fields = [
  { name: 'task', title: 'Task' },
  { name: 'progress', title: 'Progress' },
  { name: 'important', title: 'Important' },
] as DataField[]

const records = [
  { id: 1, values: { task: 'One', progress: 'Completed', important: true } },
  { id: 2, values: { task: 'Two', progress: 'In Progress', important: true } },
  { id: 3, values: { task: 'Three', progress: 'In Progress' } },
] as unknown as DataRecord[]

afterEach(() => vi.unstubAllEnvs())

describe('executeDashboardWidgetQuery', () => {
  // Case regressions/issue-search-shown-date.
  it("finds a time by the day the grid shows, in the page's time zone", () => {
    const at = [{ name: 'at', title: 'At', kind: 'datetime' }] as DataField[]
    // In Shanghai 26 December 07:00, 26 December 10:00, 25 December 12:00; and no date.
    const times = ['2026-12-25T23:00:00Z', '2026-12-26T10:00:00+08:00', '2026-12-25T04:00:00Z', 'soon', null]
    const dated = times.map((time, index) => ({ id: index + 1, values: { at: time } })) as unknown as DataRecord[]
    const found = (operator: 'is' | 'isNot', value: string | null) => {
      const query = { aggregation: 'count' as const, filters: [{ fieldName: 'at', operator, value }], columns: ['at'] }
      const result = executeDashboardWidgetQuery({ id: 'days', title: 'Days', kind: 'table', query }, dated, at)
      return result.kind === 'table' ? result.rows.map((row) => row.id) : []
    }

    vi.stubEnv('TZ', 'Asia/Shanghai')
    expect(found('is', '2026-12-26')).toEqual([1, 2])
    expect(found('is', '2026-12-25')).toEqual([3])
    expect(found('isNot', '2026-12-26')).toEqual([3, 4, 5])
    expect(found('is', '2026-12-26T01:00:00Z')).toEqual([1, 2])
    expect(found('is', 'soon')).toEqual([4])
    expect(found('is', null)).toEqual([5])

    vi.stubEnv('TZ', 'UTC')
    expect(found('is', '2026-12-26')).toEqual([2])
    expect(found('is', '2026-12-25')).toEqual([1, 3])
  })

  it('counts a time with its letters in lower case on the day the grid shows', () => {
    const at = [{ name: 'at', title: 'At', kind: 'datetime' }] as DataField[]
    const dated = [{ id: 1, values: { at: '2026-12-25t23:00:00z' } }] as unknown as DataRecord[]
    const count = (value: string) => {
      const query = { aggregation: 'count' as const, filters: [{ fieldName: 'at', operator: 'is' as const, value }] }
      return executeDashboardWidgetQuery({ id: 'days', title: 'Days', kind: 'metric', query }, dated, at)
    }
    vi.stubEnv('TZ', 'Asia/Shanghai')
    expect(count('2026-12-26')).toEqual({ kind: 'metric', value: 1 })
    expect(count('2026-12-25')).toEqual({ kind: 'metric', value: 0 })
  })

  // Case regressions/issue-chart-dates-as-shown.
  it('groups dates as their cells show them, a line through them in time', () => {
    const at = [{ name: 'at', title: 'At', kind: 'datetime', options: { dateFormat: 'dayMonthYearSlash' } }] as unknown as DataField[]
    // In Shanghai 26 December 07:00 and 10:00, 2 January; no date; no value.
    const times = ['2026-12-25T23:00:00Z', '2026-12-26T10:00:00+08:00', '2027-01-02T04:00:00Z', 'soon', null]
    const dated = times.map((time, index) => ({ id: index + 1, values: { at: time } })) as unknown as DataRecord[]
    const chart = (kind: 'line' | 'bar') => executeDashboardWidgetQuery(
      { id: 'days', title: 'Days', kind, query: { aggregation: 'count', groupByFieldName: 'at' } }, dated, at)
    vi.stubEnv('TZ', 'Asia/Shanghai')
    const days = [{ label: '26/12/2026', value: 2 }, { label: '02/01/2027', value: 1 }, { label: 'Empty', value: 1 }, { label: 'soon', value: 1 }]
    expect(chart('line')).toEqual({ kind: 'series', points: days })
    expect(chart('bar')).toEqual({ kind: 'series', points: days })
    vi.stubEnv('TZ', 'UTC')
    expect(chart('line')).toMatchObject({ points: [{ label: '25/12/2026', value: 1 }, { label: '26/12/2026', value: 1 }, {}, {}, {}] })
  })

  // Case regressions/issue-chart-dates-as-shown.
  it('goes through the hour the clocks go back in the order of the instants', () => {
    const at = [{ name: 'at', title: 'At', kind: 'datetime' }] as DataField[]
    // In New York 01:50 before the clocks go back, 01:10 after; and two times without an offset.
    const times = ['2026-11-01T06:10:00Z', '2026-11-01T05:50:00Z', '2026-11-01T03:00', '2026-10-31T23:00']
    const dated = times.map((time, index) => ({ id: index + 1, values: { at: time } })) as unknown as DataRecord[]
    vi.stubEnv('TZ', 'America/New_York')
    const chart = executeDashboardWidgetQuery({ id: 'hours', title: 'Hours', kind: 'line', query: { aggregation: 'count', groupByFieldName: 'at' } }, dated, at)
    expect(chart.kind === 'series' ? chart.points.map((point) => point.label) : []).toEqual([
      '2026/10/31 23:00',
      '2026/11/01 01:50',
      '2026/11/01 01:10',
      '2026/11/01 03:00',
    ])
  })

  it('counts filtered and boolean metric values', () => {
    const completed: DataDashboardWidget = {
      id: 'completed',
      title: 'Completed',
      kind: 'metric',
      query: {
        aggregation: 'count',
        filters: [{ fieldName: 'progress', operator: 'is', value: 'Completed' }],
      },
    }
    const important: DataDashboardWidget = {
      id: 'important',
      title: 'Important',
      kind: 'metric',
      query: { aggregation: 'countTrue', fieldName: 'important' },
    }

    expect(executeDashboardWidgetQuery(completed, records, fields)).toEqual({
      kind: 'metric',
      value: 1,
    })
    expect(executeDashboardWidgetQuery(important, records, fields)).toEqual({
      kind: 'metric',
      value: 2,
    })
  })

  it('groups records in the configured category order', () => {
    const widget: DataDashboardWidget = {
      id: 'progress',
      title: 'Progress',
      kind: 'pie',
      query: { aggregation: 'count', groupByFieldName: 'progress' },
      config: { categoryOrder: ['Completed', 'In Progress', 'Not Started'] },
    }

    expect(executeDashboardWidgetQuery(widget, records, fields)).toEqual({
      kind: 'series',
      points: [
        { label: 'Completed', value: 1 },
        { label: 'In Progress', value: 2 },
      ],
    })
  })

  it('returns requested columns for table widgets', () => {
    const widget: DataDashboardWidget = {
      id: 'important-table',
      title: 'Important tasks',
      kind: 'table',
      query: {
        aggregation: 'count',
        filters: [{ fieldName: 'important', operator: 'isNotEmpty' }],
        columns: ['task', 'progress'],
      },
    }

    expect(executeDashboardWidgetQuery(widget, records, fields)).toMatchObject({
      kind: 'table',
      columns: [
        { name: 'task', title: 'Task' },
        { name: 'progress', title: 'Progress' },
      ],
      rows: [{ id: 1 }, { id: 2 }],
    })
  })
})
