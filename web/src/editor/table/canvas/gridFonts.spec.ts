// The grid's faces on the page when a font file cannot be loaded: the grid still opens and draws
// its text in the platform's sans-serif, instead of staying blank.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Face } from './displayList'
import { FALLBACK_FAMILY, FAMILIES, GridFonts } from './gridFonts'

describe('GridFonts', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('opens without Inter when its file is missing, and draws its runs in the fallback family', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('not found', { status: 404 })))
    vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    const fonts = new GridFonts('https://kit.example/fonts/', () => undefined)

    await expect(fonts.start()).resolves.toBeUndefined()
    expect(fonts.ready(Face.Sans)).toBe(true)
    expect(fonts.family(Face.Sans)).toBe(FALLBACK_FAMILY)
  })

  it('names a face by its own family until its file fails', () => {
    const fonts = new GridFonts('https://kit.example/fonts/', () => undefined)
    expect(fonts.family(Face.Sans)).toBe(FAMILIES[Face.Sans])
    // Mono has no file in the package: its runs are still not drawn.
    expect(fonts.ready(Face.Mono)).toBe(false)
    expect(fonts.ready(Face.Mono)).toBe(false)
  })
})
