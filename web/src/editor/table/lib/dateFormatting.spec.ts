import { readFileSync } from 'node:fs'
import path from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  formatTableFieldValue,
  fromDateInputValue,
  parseTableDate,
  toDateInputValue,
} from './dateFormatting'

afterEach(() => vi.restoreAllMocks())

// Case regressions/issue-check-date-forms.
describe('parseTableDate', () => {
  type Form = { value: unknown; instant?: number; written?: number }
  const file = path.resolve(import.meta.dirname, '../../../../../crates/engine/file/tests/date_forms.json')
  const forms = JSON.parse(readFileSync(file, 'utf8')) as Form[]

  it.each(forms)('reads $value as the engine does', ({ value, instant, written }) => {
    const date = parseTableDate(value)
    if (instant !== undefined) {
      expect(date?.getTime()).toBe(instant)
    } else if (written !== undefined) {
      const clock = new Date(written)
      expect(date).toEqual(new Date(clock.getUTCFullYear(), clock.getUTCMonth(), clock.getUTCDate(), clock.getUTCHours(), clock.getUTCMinutes(), clock.getUTCSeconds(), clock.getUTCMilliseconds()))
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
