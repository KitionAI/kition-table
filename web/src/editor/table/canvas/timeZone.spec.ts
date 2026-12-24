// The page's time zone as the engine reads dates in it (case table.editor.grid/editor).
import { afterEach, describe, expect, it, vi } from 'vitest'
import { timeZoneChanges } from './timeZone'

afterEach(() => vi.restoreAllMocks())

describe('the time zone the grid reads dates in', () => {
  it('lists each change of the offset, oldest first, each as the browser reads it there', () => {
    const changes = timeZoneChanges(2000, 2030)
    expect(changes[0][0]).toBe(-8.64e15)
    for (let index = 1; index < changes.length; index += 1) {
      const [at, minutes] = changes[index]
      expect(at).toBeGreaterThan(changes[index - 1][0])
      expect(minutes).not.toBe(changes[index - 1][1])
      expect(-new Date(at).getTimezoneOffset()).toBe(minutes)
      expect(-new Date(at - 1).getTimezoneOffset()).toBe(changes[index - 1][1])
    }
    // Every instant in the range has the offset of the last change before it.
    for (const at of [Date.UTC(2001, 0, 15), Date.UTC(2015, 6, 1, 12), Date.UTC(2029, 10, 30)]) {
      const last = changes.filter(([from]) => from <= at).at(-1)
      expect(last?.[1]).toBe(-new Date(at).getTimezoneOffset())
    }
  })

  // Case regressions/issue-grid-zone-seconds: the engine takes whole minutes only.
  it('lists whole minutes where the browser counts the seconds of an old local time', () => {
    // Istanbul as Chromium 156 answers it: 1:56:56 east until October 1910, then two hours.
    const change = -1_869_875_816_000
    vi.spyOn(Date.prototype, 'getTimezoneOffset').mockImplementation(function (this: Date) {
      return this.getTime() < change ? -116.93333333333334 : -120
    })
    expect(timeZoneChanges(1900, 1920)).toEqual([[-8.64e15, 116], [change, 120]])
  })

  it('drops the seconds west of UTC too', () => {
    // Sao Paulo: 3:06:28 west until 1914.
    const change = -1_767_214_412_000
    vi.spyOn(Date.prototype, 'getTimezoneOffset').mockImplementation(function (this: Date) {
      return this.getTime() < change ? 186.46666666666667 : 180
    })
    expect(timeZoneChanges(1900, 1920)).toEqual([[-8.64e15, -186], [change, -180]])
  })
})
