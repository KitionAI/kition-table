import { parseComputedColor } from './gridSkin'

describe('parseComputedColor', () => {
  it('reads the colours browsers compute: rgb(), rgba() and a color-mix as color(srgb …)', () => {
    expect(parseComputedColor('rgb(12, 131, 117)')).toEqual([12, 131, 117, 1])
    expect(parseComputedColor('rgba(63, 209, 191, 0.2)')).toEqual([63, 209, 191, 0.2])
    const mixed = parseComputedColor('color(srgb 0.247059 0.819608 0.74902 / 0.2)')!
    expect(mixed.slice(0, 3).map(Math.round)).toEqual([63, 209, 191])
    expect(mixed[3]).toBe(0.2)
    expect(parseComputedColor('color(srgb 1 0.478431 0)')!.map(Math.round)).toEqual([255, 122, 0, 1])
  })

  it('leaves out what it cannot read, so the engine keeps its own colour', () => {
    expect(parseComputedColor('')).toBeNull()
    expect(parseComputedColor('var(--kit-surface)')).toBeNull()
    expect(parseComputedColor('oklch(0.7 0.1 180)')).toBeNull()
  })
})
