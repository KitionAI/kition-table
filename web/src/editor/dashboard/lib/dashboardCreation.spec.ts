import { describe, expect, it } from 'vitest'

import type { DataDashboard, DataField, DataTable } from '../../types/dataDocument'
import { createStarterDataDashboard } from './dashboardCreation'

function field(
  id: number,
  name: string,
  title: string,
  kind: DataField['kind'],
  order: number,
  options?: DataField['options'],
): DataField {
  return {
    id,
    userId: 1,
    documentId: 7,
    tableId: 11,
    name,
    title,
    kind,
    required: false,
    unique: false,
    readonly: false,
    isPrimary: order === 0,
    order,
    options,
    createdAt: '',
    updatedAt: '',
  }
}

const table: DataTable = {
  id: 11,
  userId: 1,
  documentId: 7,
  name: 'prospects',
  title: 'Prospects',
  description: '',
  order: 0,
  fields: [
    field(1, 'name', 'Name', 'text', 0),
    field(2, 'status', 'Status', 'singleSelect', 1, { choices: ['Open', 'Won'] }),
    field(3, 'important', 'Important', 'checkbox', 2),
    field(4, 'created', 'Created', 'date', 3),
  ],
  createdAt: '',
  updatedAt: '',
}

describe('dashboard creation', () => {
  it('builds a useful dashboard from the source table fields', () => {
    const dashboard = createStarterDataDashboard(table, [])

    expect(dashboard).toMatchObject({
      id: 'prospects-dashboard',
      title: 'Prospects Dashboard',
      order: 0,
      sourceTableId: 11,
    })
    expect(dashboard.widgets).toEqual(expect.arrayContaining([
      expect.objectContaining({ id: 'total-records', kind: 'metric' }),
      expect.objectContaining({
        id: 'checked-important',
        query: { aggregation: 'countTrue', fieldName: 'important' },
      }),
      expect.objectContaining({
        id: 'status-distribution',
        kind: 'pie',
        config: { categoryOrder: ['Open', 'Won'] },
      }),
      expect.objectContaining({ id: 'created-timeline', kind: 'line' }),
      expect.objectContaining({
        id: 'records',
        kind: 'table',
        query: {
          aggregation: 'count',
          columns: ['name', 'status', 'important', 'created'],
          limit: 10,
        },
      }),
    ]))
    expect(dashboard.layout).toHaveLength(dashboard.widgets.length)
  })

  it('uses unique titles, ids, and the next display order', () => {
    const existing = [{
      id: 'prospects-dashboard',
      title: 'Prospects Dashboard',
      order: 4,
      sourceTableId: 11,
      layout: [],
      widgets: [],
    }] satisfies DataDashboard[]

    expect(createStarterDataDashboard(table, existing)).toMatchObject({
      id: 'prospects-dashboard-2',
      title: 'Prospects Dashboard 2',
      order: 5,
    })
  })

  it('falls back to record count and a record list for a simple table', () => {
    const dashboard = createStarterDataDashboard({
      ...table,
      fields: [field(1, 'name', 'Name', 'text', 0)],
    }, [])

    expect(dashboard.widgets.map((widget) => widget.id)).toEqual(['total-records', 'records'])
    expect(dashboard.layout.find((item) => item.widgetId === 'records')?.y).toBe(2)
  })
})
