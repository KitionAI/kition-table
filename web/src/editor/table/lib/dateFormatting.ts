import type { DataDateFormat, DataField, DataFieldType } from '../../types/dataDocument'

import { minutesEast } from '../canvas/timeZone'
import { displayValue } from './tableEditorShared'

const DATE_ONLY_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/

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

function parseCalendarDate(value: string): Date | null {
  const match = DATE_ONLY_PATTERN.exec(value)
  if (!match) return null

  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const date = new Date(year, month - 1, day)

  if (
    date.getFullYear() !== year
    || date.getMonth() !== month - 1
    || date.getDate() !== day
  ) {
    return null
  }

  return date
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

function parseFieldDate(field: Pick<DataField, 'kind'>, value: string): Date | null {
  if (field.kind === 'date' && DATE_ONLY_PATTERN.test(value)) {
    return parseCalendarDate(value)
  }

  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? null : date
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

  const date = parseFieldDate(field, text)
  if (!date) return text

  return formatWithPattern(date, getTableDateFormat(field))
}

export function toDateInputValue(
  inputType: 'date' | 'datetime-local',
  value: unknown,
): string {
  const text = displayValue(value)
  if (!text) return ''

  if (inputType === 'date' && DATE_ONLY_PATTERN.test(text)) {
    return parseCalendarDate(text) ? text : ''
  }

  const date = new Date(text)
  if (Number.isNaN(date.getTime())) return ''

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
