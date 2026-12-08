import type {
  DataDashboardWidget,
  DataField,
  DataRecord,
  DataRecordValue,
} from '../../types/dataDocument'

export type DashboardMetricResult = {
  kind: 'metric'
  value: number
}

export type DashboardSeriesPoint = {
  label: string
  value: number
}

export type DashboardSeriesResult = {
  kind: 'series'
  points: DashboardSeriesPoint[]
}

export type DashboardTableResult = {
  kind: 'table'
  columns: Array<{ name: string; title: string }>
  rows: Array<{ id: number; values: Record<string, DataRecordValue> }>
}

export type DashboardQueryResult =
  | DashboardMetricResult
  | DashboardSeriesResult
  | DashboardTableResult

/** How a chart names the group of records with no value, and of those holding an attachment. */
export type DashboardGroupLabels = { empty: string; attachment: string }

const EN_GROUP_LABELS: DashboardGroupLabels = { empty: 'Empty', attachment: 'Attachment' }

export function executeDashboardWidgetQuery(
  widget: DataDashboardWidget,
  records: DataRecord[],
  fields: DataField[],
  labels: DashboardGroupLabels = EN_GROUP_LABELS,
): DashboardQueryResult {
  const filtered = records.filter((record) => (
    (widget.query.filters || []).every((filter) => {
      const value = record.values?.[filter.fieldName] ?? null
      switch (filter.operator) {
        case 'equals':
          return valuesEqual(value, filter.value ?? null)
        case 'notEquals':
          return !valuesEqual(value, filter.value ?? null)
        case 'truthy':
          return isTruthyValue(value)
        case 'falsy':
          return !isTruthyValue(value)
        default:
          return true
      }
    })
  ))

  if (widget.kind === 'table') {
    const requestedColumns = new Set(widget.query.columns || [])
    const columns = fields
      .filter((field) => requestedColumns.has(field.name))
      .map((field) => ({ name: field.name, title: field.title }))
    return {
      kind: 'table',
      columns,
      rows: filtered.slice(0, widget.query.limit || 10).map((record) => ({
        id: record.id,
        values: record.values,
      })),
    }
  }

  const groupFieldName = widget.query.groupByFieldName
  if (groupFieldName) {
    const counts = new Map<string, number>()
    filtered.forEach((record) => {
      const label = displayGroupValue(record.values?.[groupFieldName] ?? null, labels)
      const increment = widget.query.aggregation === 'countTrue'
        ? Number(isTruthyValue(record.values?.[widget.query.fieldName || ''] ?? null))
        : 1
      counts.set(label, (counts.get(label) || 0) + increment)
    })
    const categoryOrder = widget.config?.categoryOrder || []
    const categoryIndex = new Map(categoryOrder.map((label, index) => [label, index]))
    const points = Array.from(counts, ([label, value]) => ({ label, value }))
      .sort((left, right) => {
        const leftIndex = categoryIndex.get(left.label)
        const rightIndex = categoryIndex.get(right.label)
        if (leftIndex != null || rightIndex != null) {
          return (leftIndex ?? Number.MAX_SAFE_INTEGER) - (rightIndex ?? Number.MAX_SAFE_INTEGER)
        }
        if (widget.kind === 'line') {
          return left.label.localeCompare(right.label, undefined, { numeric: true })
        }
        return right.value - left.value || left.label.localeCompare(right.label)
      })
    return { kind: 'series', points }
  }

  return {
    kind: 'metric',
    value: widget.query.aggregation === 'countTrue'
      ? filtered.filter((record) => (
        isTruthyValue(record.values?.[widget.query.fieldName || ''] ?? null)
      )).length
      : filtered.length,
  }
}

function valuesEqual(left: DataRecordValue, right: DataRecordValue) {
  if (left === right) return true
  return JSON.stringify(left) === JSON.stringify(right)
}

function isTruthyValue(value: DataRecordValue) {
  if (Array.isArray(value)) return value.length > 0
  if (value && typeof value === 'object') return true
  return Boolean(value)
}

function displayGroupValue(value: DataRecordValue, labels: DashboardGroupLabels) {
  if (value == null || value === '') return labels.empty
  if (Array.isArray(value)) return value.join(', ') || labels.empty
  if (typeof value === 'object') return labels.attachment
  return String(value)
}
