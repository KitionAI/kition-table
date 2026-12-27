import type { DataDateFormat, DataField, DataFieldType } from '../../types/dataDocument'

import { engineOffset, ZONE_END } from '../canvas/timeZone'
import { displayValue } from './tableEditorShared'

/** ISO 8601, a space for the `T` too, `T` and `Z` in lower case too, the seconds and the offset left out or not. */
const DATE_PATTERN = /^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T ](\d{1,2}):(\d{1,2})(?::(\d{1,2})(\.\d+)?)?\s*(Z|[+-]\d{2}:?(?:\d{2})?)?)?$/i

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
 * A date as a cell shows it: its clock reading, as the Unix milliseconds of the same reading in UTC
 * (read it with the `getUTC` functions), and the offset it is read with, in minutes east.
 */
export interface TableDate {
  wall: number
  offset: number
}

/** The milliseconds of a clock reading in UTC. `Date.UTC` takes a year below 100 for one of the 1900s. */
function clockReading(year: number, month: number, day: number, hour: number, minute: number, second: number, milliseconds: number): number {
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return date.setUTCHours(hour, minute, second, milliseconds)
}

/** The clock reading of an instant (Unix milliseconds) in the page's time zone, as the grid shows it; `null` for one past the calendar. */
function inPageZone(instant: number): TableDate | null {
  const date = new Date(instant)
  if (Number.isNaN(date.getTime())) return null
  const offset = engineOffset(date.getTime())
  return { wall: date.getTime() + offset * 60_000, offset }
}

/**
 * The date a cell's value holds, as the engine reads it for the grid and the filter (`date_wall`;
 * both are tested by `crates/engine/file/tests/date_forms.json`): a number is an instant in Unix
 * milliseconds, a text ISO 8601. A day and a time without an offset are as they are written, in
 * every time zone, an hour the page's clock skips too. `null` for a value that is no date.
 */
export function parseTableDate(value: unknown): TableDate | null {
  if (typeof value === 'number') return inPageZone(value)
  const match = DATE_PATTERN.exec(displayValue(value).trim())
  if (!match) return null
  const [year, month, day, hour, minute, second] = match.slice(1, 7).map((part) => Number(part ?? 0))
  const milliseconds = Number((match[7] ?? '').slice(1, 4).padEnd(3, '0'))
  const wall = clockReading(year, month, day, hour, minute, second, milliseconds)
  const written = new Date(wall)
  // The calendar has no 30 February and the clock no 25:00.
  if (written.getUTCMonth() !== month - 1 || written.getUTCDate() !== day || hour > 23 || minute > 59 || second > 59) return null
  const offset = match[8]
  if (!offset) return { wall, offset: 0 }
  const digits = offset.replace(/\D/g, '').padEnd(4, '0')
  const [hours, minutes] = [Number(digits.slice(0, 2)), Number(digits.slice(2))]
  if (hours > 23 || minutes > 59) return null
  return inPageZone(wall - (hours * 60 + minutes) * (offset.startsWith('-') ? -1 : 1) * 60_000)
}

/** The instant of a date (Unix milliseconds): one written without an offset is a clock reading of the page's own. */
export function tableDateInstant({ wall, offset }: TableDate): number {
  const instant = wall - (offset || engineOffset(wall)) * 60_000
  return offset ? instant : wall - engineOffset(instant) * 60_000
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

function timezoneLabel(offsetMinutes: number): string {
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const absoluteMinutes = Math.abs(offsetMinutes)
  const hours = Math.floor(absoluteMinutes / 60)
  const minutes = absoluteMinutes % 60
  return `GMT${sign}${hours}${minutes ? `:${pad(minutes)}` : ''}`
}

/** The year, month and day of a clock reading, each in all its digits. */
function dayParts(date: Date): [string, string, string] {
  return [String(date.getUTCFullYear()).padStart(4, '0'), pad(date.getUTCMonth() + 1), pad(date.getUTCDate())]
}

function formatWithPattern({ wall, offset }: TableDate, format: DataDateFormat): string {
  const date = new Date(wall)
  const [year, month, day] = dayParts(date)
  const time = `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}`

  switch (format) {
    case 'yearMonthDayTimeSlash':
      return `${year}/${month}/${day} ${time}`
    case 'yearMonthDayTimeZoneSlash':
      return `${year}/${month}/${day} ${time} (${timezoneLabel(offset)})`
    case 'yearMonthDayDash':
      return `${year}-${month}-${day}`
    case 'yearMonthDayTimeDash':
      return `${year}-${month}-${day} ${time}`
    case 'yearMonthDayTimeZoneDash':
      return `${year}-${month}-${day} ${time} (${timezoneLabel(offset)})`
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

/** Whether a field's cells hold dates. */
export function isTableDateField(field: Pick<DataField, 'kind'>): boolean {
  return field.kind === 'date' || field.kind === 'datetime' || field.kind === 'createdTime' || field.kind === 'lastModifiedTime'
}

export function formatTableFieldValue(
  field: Pick<DataField, 'kind' | 'options'>,
  value: unknown,
): string {
  const text = displayValue(value)
  if (!text) return ''

  if (!isTableDateField(field)) return text

  const date = parseTableDate(value)
  if (!date) return text

  return formatWithPattern(date, getTableDateFormat(field))
}

export function toDateInputValue(
  inputType: 'date' | 'datetime-local',
  value: unknown,
): string {
  const parsed = parseTableDate(value)
  if (!parsed) return ''

  const date = new Date(parsed.wall)
  const datePart = dayParts(date).join('-')
  if (inputType === 'date') return datePart

  return `${datePart}T${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}:${pad(date.getUTCSeconds())}`
}

export function fromDateInputValue(
  inputType: 'date' | 'datetime-local',
  value: string,
): string {
  if (!value || inputType === 'date') return value

  // What the grid shows with the last offset it has is typed with it too.
  const wall = parseTableDate(value)?.wall
  const date = wall != null && wall >= ZONE_END ? new Date(wall - engineOffset(wall) * 60_000) : new Date(value)
  if (Number.isNaN(date.getTime())) return value

  return date.toISOString()
}
