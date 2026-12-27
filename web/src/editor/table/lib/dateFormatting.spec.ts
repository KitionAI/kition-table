import { readFileSync } from 'node:fs'
import path from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { minutesEast, timeZoneChanges } from '../canvas/timeZone'
import {
  formatTableFieldValue,
  fromDateInputValue,
  parseTableDate,
  toDateInputValue,
} from './dateFormatting'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllEnvs()
})

// Case regressions/issue-check-date-forms.
describe('parseTableDate', () => {
  type Form = { value: unknown; instant?: number; written?: number }
  const file = path.resolve(import.meta.dirname, '../../../../../crates/engine/file/tests/date_forms.json')
  const forms = JSON.parse(readFileSync(file, 'utf8')) as Form[]

  it.each(forms)('reads $value as the engine does', ({ value, instant, written }) => {
    const date = parseTableDate(value)
    if (instant !== undefined) {
      const offset = minutesEast(new Date(instant))
      expect(date).toEqual({ wall: instant + offset * 60_000, offset })
    } else if (written !== undefined) {
      expect(date).toEqual({ wall: written, offset: 0 })
    } else {
      expect(date).toBeNull()
      // Shown as it is stored, and the date picker starts empty.
      expect(formatTableFieldValue({ kind: 'datetime' }, value)).toBe(String(value))
      expect(toDateInputValue('datetime-local', value)).toBe('')
    }
  })

  it('shows and edits a time stored as a number, and a day in a date-time field as it is written', () => {
    const [stored, day] = [{ kind: 'datetime' as const }, '2026-06-13']
    expect(formatTableFieldValue(stored, 1781375400000)).toBe(formatTableFieldValue(stored, '2026-06-13T18:30:00Z'))
    expect(toDateInputValue('datetime-local', 1781375400000)).toBe(toDateInputValue('datetime-local', '2026-06-13T18:30:00Z'))
    expect(formatTableFieldValue(stored, day)).toBe('2026/06/13 00:00')
  })

  it('shows and edits a year below 100 as that year', () => {
    expect(formatTableFieldValue({ kind: 'date' }, '0099-01-02')).toBe('0099/01/02')
    expect(toDateInputValue('date', '0099-01-02')).toBe('0099-01-02')
    expect(toDateInputValue('datetime-local', '0099-01-02T10:05:00')).toBe('0099-01-02T10:05:00')
    expect(fromDateInputValue('datetime-local', '0099-01-02T10:05:00')).toMatch(/^0099-01-0[123]T/)
  })

  it("keeps the clock reading of a time without an offset, an hour the page's clock skips too", () => {
    vi.stubEnv('TZ', 'America/Los_Angeles')
    // The clocks go from 2:00 to 3:00 that night: a local `Date` has no 2:30.
    expect(new Date(2026, 2, 8, 2, 30).getHours()).toBe(3)
    const zoned = { kind: 'datetime' as const, options: { dateFormat: 'yearMonthDayTimeZoneDash' as const } }
    expect(formatTableFieldValue(zoned, '2026-03-08T02:30')).toBe('2026-03-08 02:30 (GMT+0)')
    expect(toDateInputValue('datetime-local', '2026-03-08T02:30')).toBe('2026-03-08T02:30:00')
    // An instant is read by the page's clock, before and after.
    expect(formatTableFieldValue(zoned, '2026-03-08T09:59:00Z')).toBe('2026-03-08 01:59 (GMT-8)')
    expect(formatTableFieldValue(zoned, '2026-03-08T10:00:00Z')).toBe('2026-03-08 03:00 (GMT-7)')
  })
})

// Case regressions/issue-dates-past-2100: the engine is given the changes of the offset until 2100.
describe('a date past the years the engine knows the time zone of', () => {
  it('is shown and typed with the last offset the grid has', () => {
    vi.stubEnv('TZ', 'America/New_York')
    const [, winter] = timeZoneChanges(2090, 2100).at(-1)!
    expect(winter).toBe(-300)
    const stored = '2150-07-01T12:00:00.000Z'
    // The page's own clock is on summer time then.
    expect(new Date(stored).getHours()).toBe(8)
    expect(formatTableFieldValue({ kind: 'datetime' }, stored)).toBe('2150/07/01 07:00')
    expect(toDateInputValue('datetime-local', stored)).toBe('2150-07-01T07:00:00')
    expect(fromDateInputValue('datetime-local', '2150-07-01T07:00:00')).toBe(stored)
    expect(formatTableFieldValue({ kind: 'datetime' }, '2099-07-01T12:00:00Z')).toBe('2099/07/01 08:00')
    // Before a place had a standard time both read its own: New York's was 4:56 behind until 1883.
    expect(timeZoneChanges()[0][1]).toBe(minutesEast(new Date('1850-07-01T12:00:00Z')))
  })
})

describe('formatTableFieldValue', () => {
  it('formats date-only values without changing the calendar day', () => {
    expect(formatTableFieldValue({ kind: 'date' }, '2026-07-23')).toBe('2026/07/23')
  })

  it('formats ISO timestamps as 24-hour date and time values', () => {
    const value = '2026-07-23T04:14:47Z'
    const formatted = formatTableFieldValue({ kind: 'datetime' }, value)

    expect(formatted).not.toBe(value)
    expect(formatted).toMatch(/^2026\/\d{2}\/\d{2} \d{2}:\d{2}$/)
  })

  it('uses the configured date format and optional timezone suffix', () => {
    const value = '2026-07-23T04:14:47Z'

    expect(formatTableFieldValue({
      kind: 'datetime',
      options: { dateFormat: 'yearMonthDayTimeZoneDash' },
    }, value)).toMatch(/^2026-\d{2}-\d{2} \d{2}:\d{2} \(GMT[+-]\d{1,2}(?::\d{2})?\)$/)
    expect(formatTableFieldValue({
      kind: 'datetime',
      options: { dateFormat: 'dayMonthYearSlash' },
    }, value)).toMatch(/^\d{2}\/\d{2}\/2026$/)
  })

  // Case regressions/issue-grid-zone-seconds.
  it('labels a zone in whole minutes where the browser counts the seconds of an old local time', () => {
    vi.spyOn(Date.prototype, 'getTimezoneOffset').mockReturnValue(-116.93333333333334)
    expect(formatTableFieldValue({
      kind: 'datetime',
      options: { dateFormat: 'yearMonthDayTimeZoneDash' },
    }, '1905-01-15T12:00:00Z')).toMatch(/ \(GMT\+1:56\)$/)
  })

  it('keeps invalid date values visible instead of normalizing them', () => {
    expect(formatTableFieldValue({ kind: 'date' }, '2026-02-30')).toBe('2026-02-30')
    expect(formatTableFieldValue({ kind: 'datetime' }, 'not-a-date')).toBe('not-a-date')
  })

  it('leaves non-date field values unchanged', () => {
    expect(formatTableFieldValue({ kind: 'text' }, '2026-07-23T04:14:47Z')).toBe(
      '2026-07-23T04:14:47Z',
    )
  })

  it('converts stored timestamps to native editor values and back', () => {
    const stored = '2026-07-23T04:14:47Z'
    const editorValue = toDateInputValue('datetime-local', stored)
    const saved = fromDateInputValue('datetime-local', editorValue)

    expect(editorValue).toMatch(/^2026-\d{2}-\d{2}T\d{2}:\d{2}:47$/)
    expect(new Date(saved).getTime()).toBe(new Date(stored).getTime())
    expect(toDateInputValue('date', '2026-07-23')).toBe('2026-07-23')
  })
})
