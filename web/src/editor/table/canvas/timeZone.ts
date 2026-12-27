/**
 * The page's time zone as the engine reads dates in it (`zone` of `gridAxes` and `gridOpen`): the UTC offset in
 * minutes east from each instant on where it changes, between `from` and `to` (years), oldest
 * first. The engine has no time zone database; the browser's, read once here, carries its daylight
 * saving rules, so the grid shows an instant's wall time as `Date` does in the page, and a filter
 * finds it on that day.
 */
const WEEK = 7 * 86_400_000
/** Before every instant a date can name (`new Date` refuses earlier ones). */
const FIRST = -8.64e15

/** The years whose changes the engine is given: from before any place had a standard time. */
const [FROM, TO] = [1800, 2100]

/** From here on the engine has no more changes: it reads every later instant with the last offset. */
export const ZONE_END = Date.UTC(TO, 0, 1)

/**
 * The page's UTC offset at `date`, in whole minutes east. A browser may count the seconds of an old
 * local time (Istanbul before 1910 is 116.93 minutes in Chromium 156); the engine takes whole
 * minutes, so the seconds are dropped.
 */
export function minutesEast(date: Date): number {
  return Math.trunc(-date.getTimezoneOffset())
}

/** The offset the engine reads `instant` (Unix milliseconds) with: the page's, from {@link ZONE_END} on the last it has. */
export function engineOffset(instant: number): number {
  return minutesEast(new Date(Math.min(instant, ZONE_END)))
}

let cached: Array<[number, number]> | null = null

export function timeZoneChanges(from = FROM, to = TO): Array<[number, number]> {
  if (cached && from === FROM && to === TO) return cached
  const offset = (at: number) => minutesEast(new Date(at))
  const end = Date.UTC(to, 0, 1)
  let at = Date.UTC(from, 0, 1)
  let current = offset(at)
  const changes: Array<[number, number]> = [[FIRST, current]]
  while (at < end) {
    const next = Math.min(at + WEEK, end)
    if (offset(next) !== current) {
      // The first millisecond with the new offset.
      let low = at
      let high = next
      while (high - low > 1) {
        const middle = Math.floor((low + high) / 2)
        if (offset(middle) === current) low = middle
        else high = middle
      }
      current = offset(high)
      changes.push([high, current])
      at = high
      continue
    }
    at = next
  }
  if (from === FROM && to === TO) cached = changes
  return changes
}
