import type {
  DataDashboardWidget,
  DataField,
  DataRecord,
  DataRecordValue,
} from '../../types/dataDocument'
import { formatTableFieldValue, isTableDateField, parseTableDate, tableDateInstant } from '../../table/lib/dateFormatting'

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
  columns: DataField[]
  rows: Array<{ id: number; values: Record<string, DataRecordValue> }>
}

export type DashboardQueryResult =
  | DashboardMetricResult
  | DashboardSeriesResult
  | DashboardTableResult

/** How a chart names the group of records with no value, and of those holding an attachment. */
export type DashboardGroupLabels = { empty: string; attachment: string }

/** A day, in milliseconds. */
const DAY = 86_400_000

const EN_GROUP_LABELS: DashboardGroupLabels = { empty: 'Empty', attachment: 'Attachment' }

export function executeDashboardWidgetQuery(
  widget: DataDashboardWidget,
  records: DataRecord[],
  fields: DataField[],
  labels: DashboardGroupLabels = EN_GROUP_LABELS,
): DashboardQueryResult {
  const filtered = records.filter((record) => (
    (widget.query.filters || []).every((filter) => {
      const field = fields.find((item) => item.name === filter.fieldName)
      const value = record.values?.[filter.fieldName] ?? null
      switch (filter.operator) {
        case 'is':
          return isValue(field, value, filter.value ?? null)
        case 'isNot':
          return !isValue(field, value, filter.value ?? null)
        case 'isNotEmpty':
          return isTruthyValue(value)
        case 'isEmpty':
          return !isTruthyValue(value)
        default:
          return true
      }
    })
  ))

  if (widget.kind === 'table') {
    const requestedColumns = new Set(widget.query.columns || [])
    const columns = fields.filter((field) => requestedColumns.has(field.name))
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
    const groupField = fields.find((field) => field.name === groupFieldName)
    // The earliest instant of each group, which a line follows: its label may start with the day or the
    // month, and the hour the clocks go back is there twice.
    const dates = new Map<string, number>()
    filtered.forEach((record) => {
      const value = record.values?.[groupFieldName] ?? null
      const label = displayGroupValue(groupField, value, labels)
      const date = groupField && isTableDateField(groupField) ? parseTableDate(value) : null
      if (date) dates.set(label, Math.min(dates.get(label) ?? Infinity, tableDateInstant(date)))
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
          const [leftDate, rightDate] = [dates.get(left.label) ?? Infinity, dates.get(right.label) ?? Infinity]
          if (leftDate !== rightDate) return leftDate < rightDate ? -1 : 1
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

/**
 * Whether a widget's filter finds `wanted` in a cell of `field`: in a date field the day the grid
 * shows, in the page's time zone; in any other the same value.
 */
function isValue(field: DataField | undefined, value: DataRecordValue, wanted: DataRecordValue) {
  if (field && isTableDateField(field)) {
    const [shown, day] = [parseTableDate(value), parseTableDate(wanted)]
    if (shown && day) return Math.floor(shown.wall / DAY) === Math.floor(day.wall / DAY)
  }
  return valuesEqual(value, wanted)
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

/** The name of a record's group: in a date field the text its cell shows. */
function displayGroupValue(field: DataField | undefined, value: DataRecordValue, labels: DashboardGroupLabels) {
  if (value == null || value === '') return labels.empty
  if (Array.isArray(value)) return value.join(', ') || labels.empty
  if (typeof value === 'object') return labels.attachment
  return field && isTableDateField(field) ? formatTableFieldValue(field, value) : String(value)
}
