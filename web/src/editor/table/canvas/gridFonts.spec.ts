// The grid's font on the page when its file cannot be loaded: the grid's layout fails with an error
// that names the file (the page shows it in the grid's place), and Try again fetches it again.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { GridFonts } from './gridFonts'

describe('GridFonts', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('fails with the font file and its HTTP status, and fetches it again when asked again', async () => {
    const fetch = vi.fn(async () => new Response('not found', { status: 404 }))
    vi.stubGlobal('fetch', fetch)
    const fonts = new GridFonts('https://kit.example/fonts/', () => undefined)

    await expect(fonts.start()).rejects.toThrow("The grid's font https://kit.example/fonts/inter/Inter-Variable.ttf could not be loaded: HTTP 404")
    await expect(fonts.start()).rejects.toThrow('HTTP 404')
    expect(fetch).toHaveBeenCalledTimes(2)
  })

  it('names the network error when the file cannot be fetched at all', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('Load failed') }))
    const fonts = new GridFonts('https://kit.example/fonts/', () => undefined)

    await expect(fonts.start()).rejects.toThrow("The grid's font https://kit.example/fonts/inter/Inter-Variable.ttf could not be loaded: Load failed")
  })
})
