import type { DataDateFormat, DataField, DataFieldType } from '../../types/dataDocument'

import { minutesEast } from '../canvas/timeZone'
import { displayValue } from './tableEditorShared'

/** ISO 8601, a space for the `T` too, the seconds and the offset left out or not. */
const DATE_PATTERN = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T ](\d{1,2}):(\d{1,2})(?::(\d{1,2})(\.\d+)?)?\s*(Z|[+-]\d{2}:?(?:\d{2})?)?)?$/

export const TABLE_DATE_FORMATS: DataDateFormat[] = [
  'yearMonthDaySlash',
  'yearMonthDayTimeSlash',
  'yearMonthDayTimeZoneSlash',
  'yearMonthDayDash',
  'yearMonthDayTimeDash',
  'yearMonthDayTimeZoneDash',
  'monthDayDash',
  'monthDayYearSlash',
  'dayMonthYearSlash',
]

const DATE_FORMAT_SET = new Set<DataDateFormat>(TABLE_DATE_FORMATS)

function pad(value: number): string {
  return String(value).padStart(2, '0')
}

/**
 * The date a cell's value holds, as the engine reads it for the grid and the filter (`date_wall`;
 * both are tested by `crates/engine/file/tests/date_forms.json`): a number is an instant in Unix
 * milliseconds, a text ISO 8601. A day and a time without an offset are the page's local ones, so
 * they show as they are written. `null` for a value that is no date.
 */
export function parseTableDate(value: unknown): Date | null {
  if (typeof value === 'number') {
    const date = new Date(value)
    return Number.isNaN(date.getTime()) ? null : date
  }
  const match = DATE_PATTERN.exec(displayValue(value).trim())
  if (!match) return null
  const [year, month, day, hour, minute, second] = match.slice(1, 7).map((part) => Number(part ?? 0))
  const milliseconds = Math.trunc(Number(match[7] ?? 0) * 1000)
  const written = new Date(Date.UTC(year, month - 1, day))
  // The calendar has no 30 February and the clock no 25:00.
  if (written.getUTCMonth() !== month - 1 || written.getUTCDate() !== day || hour > 23 || minute > 59 || second > 59) return null
  const offset = match[8]
  if (!offset) return new Date(year, month - 1, day, hour, minute, second, milliseconds)
  const digits = offset.replace(/\D/g, '').padEnd(4, '0')
  const minutes = (Number(digits.slice(0, 2)) * 60 + Number(digits.slice(2))) * (offset.startsWith('-') ? -1 : 1)
  return new Date(Date.UTC(year, month - 1, day, hour, minute - minutes, second, milliseconds))
}

function defaultDateFormat(type: DataFieldType): DataDateFormat {
  return type === 'date' ? 'yearMonthDaySlash' : 'yearMonthDayTimeSlash'
}

export function getTableDateFormat(field: Pick<DataField, 'kind' | 'options'>): DataDateFormat {
  const configured = field.options?.dateFormat
  return typeof configured === 'string' && DATE_FORMAT_SET.has(configured as DataDateFormat)
    ? configured as DataDateFormat
    : defaultDateFormat(field.kind)
}

function timezoneLabel(date: Date): string {
  const offsetMinutes = minutesEast(date)
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const absoluteMinutes = Math.abs(offsetMinutes)
  const hours = Math.floor(absoluteMinutes / 60)
  const minutes = absoluteMinutes % 60
  return `GMT${sign}${hours}${minutes ? `:${pad(minutes)}` : ''}`
}

function formatWithPattern(date: Date, format: DataDateFormat): string {
  const year = String(date.getFullYear())
  const month = pad(date.getMonth() + 1)
  const day = pad(date.getDate())
  const time = `${pad(date.getHours())}:${pad(date.getMinutes())}`

  switch (format) {
    case 'yearMonthDayTimeSlash':
      return `${year}/${month}/${day} ${time}`
    case 'yearMonthDayTimeZoneSlash':
      return `${year}/${month}/${day} ${time} (${timezoneLabel(date)})`
    case 'yearMonthDayDash':
      return `${year}-${month}-${day}`
    case 'yearMonthDayTimeDash':
      return `${year}-${month}-${day} ${time}`
    case 'yearMonthDayTimeZoneDash':
      return `${year}-${month}-${day} ${time} (${timezoneLabel(date)})`
    case 'monthDayDash':
      return `${month}-${day}`
    case 'monthDayYearSlash':
      return `${month}/${day}/${year}`
    case 'dayMonthYearSlash':
      return `${day}/${month}/${year}`
    case 'yearMonthDaySlash':
    default:
      return `${year}/${month}/${day}`
  }
}

export function formatTableFieldValue(
  field: Pick<DataField, 'kind' | 'options'>,
  value: unknown,
): string {
  const text = displayValue(value)
  if (!text) return ''

  const isDateField = field.kind === 'date'
    || field.kind === 'datetime'
    || field.kind === 'createdTime'
    || field.kind === 'lastModifiedTime'
  if (!isDateField) return text

  const date = parseTableDate(value)
  if (!date) return text

  return formatWithPattern(date, getTableDateFormat(field))
}

export function toDateInputValue(
  inputType: 'date' | 'datetime-local',
  value: unknown,
): string {
  const date = parseTableDate(value)
  if (!date) return ''

  const datePart = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
  if (inputType === 'date') return datePart

  return `${datePart}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
}

export function fromDateInputValue(
  inputType: 'date' | 'datetime-local',
  value: string,
): string {
  if (!value || inputType === 'date') return value

  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value

  return date.toISOString()
}
