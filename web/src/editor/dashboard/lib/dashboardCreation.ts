import type {
  DashboardLayoutItem,
  DataDashboard,
  DataDashboardWidget,
  DataField,
  DataTable,
} from '../../types/dataDocument'

/** The starter dashboard's texts in English, for callers without the editor's translator. */
const EN_STARTER: Record<string, string> = {
  data: 'Data',
  title: '{{table}} Dashboard',
  totalRecords: 'Total records',
  allRecordsIn: 'All records in {{table}}',
  records: 'records',
  checkedRecords: 'Records where {{field}} is checked',
  distribution: '{{field}} distribution',
  countBy: 'Record count by {{field}}',
  timeline: '{{field}} timeline',
  recordList: 'Records',
  liveRecords: 'Live records from {{table}}',
}

type Translate = (key: string, values?: Record<string, string>) => string

/**
 * A first dashboard for `table`: its record count, a checkbox's count, a choice's distribution, a
 * date's timeline and the records. Its titles are in the editor's language with `t` (the keys
 * `dashboard.starter.*`), in English without it.
 */
export function createStarterDataDashboard(
  table: DataTable,
  existingDashboards: DataDashboard[],
  t?: Translate,
): DataDashboard {
  const say = (key: string, values: Record<string, string> = {}) =>
    t ? t(`dashboard.starter.${key}`, values) : EN_STARTER[key].replace(/\{\{(\w+)\}\}/g, (_, name: string) => values[name] ?? '')
  const sourceTitle = table.title.trim() || say('data')
  const title = createUniqueTitle(say('title', { table: sourceTitle }), existingDashboards)
  const id = createUniqueId(slugify(title) || 'dashboard', existingDashboards)
  const fields = [...(table.fields || [])].sort((left, right) => left.order - right.order)
  const checkboxField = fields.find((field) => field.kind === 'checkbox')
  const selectField = fields.find((field) => field.kind === 'singleSelect')
  const dateField = fields.find((field) => (
    field.kind === 'date'
    || field.kind === 'datetime'
    || field.kind === 'createdTime'
    || field.kind === 'lastModifiedTime'
  ))
  const widgets: DataDashboardWidget[] = []
  const layout: DashboardLayoutItem[] = []

  addWidget(widgets, layout, {
    widget: {
      id: 'total-records',
      title: say('totalRecords'),
      description: say('allRecordsIn', { table: sourceTitle }),
      kind: 'metric',
      query: { aggregation: 'count' },
      config: { valueLabel: say('records') },
    },
    layout: { x: 0, y: 0, width: 3, height: 2, minWidth: 2, minHeight: 2 },
  })

  if (checkboxField) {
    addWidget(widgets, layout, {
      widget: {
        id: `checked-${slugify(checkboxField.name) || 'field'}`,
        title: checkboxField.title,
        description: say('checkedRecords', { field: checkboxField.title }),
        kind: 'metric',
        query: { aggregation: 'countTrue', fieldName: checkboxField.name },
        config: { valueLabel: say('records') },
      },
      layout: { x: 3, y: 0, width: 3, height: 2, minWidth: 2, minHeight: 2 },
    })
  }

  if (selectField) {
    addWidget(widgets, layout, {
      widget: {
        id: `${slugify(selectField.name) || 'field'}-distribution`,
        title: say('distribution', { field: selectField.title }),
        description: say('countBy', { field: selectField.title }),
        kind: 'pie',
        query: { aggregation: 'count', groupByFieldName: selectField.name },
        config: {
          categoryOrder: Array.isArray(selectField.options?.choices)
            ? selectField.options.choices
            : undefined,
        },
      },
      layout: { x: 0, y: 2, width: 6, height: 4, minWidth: 4, minHeight: 3 },
    })
  }

  if (dateField) {
    addWidget(widgets, layout, {
      widget: {
        id: `${slugify(dateField.name) || 'field'}-timeline`,
        title: say('timeline', { field: dateField.title }),
        description: say('countBy', { field: dateField.title }),
        kind: 'line',
        query: { aggregation: 'count', groupByFieldName: dateField.name },
      },
      layout: {
        x: selectField ? 6 : 0,
        y: 2,
        width: 6,
        height: 4,
        minWidth: 4,
        minHeight: 3,
      },
    })
  }

  const columns = fields.slice(0, 5).map((field) => field.name)
  addWidget(widgets, layout, {
    widget: {
      id: 'records',
      title: say('recordList'),
      description: say('liveRecords', { table: sourceTitle }),
      kind: 'table',
      query: { aggregation: 'count', columns, limit: 10 },
    },
    layout: {
      x: 0,
      y: selectField || dateField ? 6 : 2,
      width: 12,
      height: 5,
      minWidth: 5,
      minHeight: 4,
    },
  })

  return {
    id,
    title,
    order: existingDashboards.reduce((maximum, dashboard) => (
      Math.max(maximum, dashboard.order)
    ), -1) + 1,
    sourceTableId: table.id,
    layout,
    widgets,
  }
}

function addWidget(
  widgets: DataDashboardWidget[],
  layout: DashboardLayoutItem[],
  item: {
    widget: DataDashboardWidget
    layout: Omit<DashboardLayoutItem, 'widgetId'>
  },
) {
  widgets.push(item.widget)
  layout.push({ widgetId: item.widget.id, ...item.layout })
}

function createUniqueTitle(baseTitle: string, dashboards: DataDashboard[]) {
  const existingTitles = new Set(dashboards.map((dashboard) => dashboard.title.toLowerCase()))
  if (!existingTitles.has(baseTitle.toLowerCase())) return baseTitle
  let suffix = 2
  while (existingTitles.has(`${baseTitle} ${suffix}`.toLowerCase())) suffix += 1
  return `${baseTitle} ${suffix}`
}

function createUniqueId(baseId: string, dashboards: DataDashboard[]) {
  const existingIds = new Set(dashboards.map((dashboard) => dashboard.id))
  if (!existingIds.has(baseId)) return baseId
  let suffix = 2
  while (existingIds.has(`${baseId}-${suffix}`)) suffix += 1
  return `${baseId}-${suffix}`
}

function slugify(value: string) {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
}
