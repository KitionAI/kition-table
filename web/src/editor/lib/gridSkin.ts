import { useEffect, useState } from 'react'

/** The interface colours the engine draws the grid with (`gridAxes`' `palette`), each `#rrggbb`. */
export type GridPalette = Partial<Record<'paper' | 'text' | 'muted' | 'line' | 'divider' | 'header' | 'chip' | 'accent', string>>

/** The host's skin as the grid reads it: light or dark, the brand and the palette. */
export type GridSkin = { theme: 'light' | 'dark'; brand: string | null; palette: GridPalette }

/** Which of the editor's theme variables (src/styles/theme.css, from the host's tokens) each palette colour is. */
const SOURCES: Array<[keyof GridPalette, string]> = [
  ['paper', '--background'],
  ['text', '--foreground'],
  ['muted', '--muted-foreground'],
  ['line', '--border'],
  ['divider', '--hairline-strong'],
  ['header', '--surface-soft'],
  ['chip', '--muted'],
  ['accent', '--accent'],
]

type Rgba = [number, number, number, number]

/** A computed colour (`rgb()`, `rgba()` or `color(srgb …)`, as browsers give a `color-mix`) as straight RGBA, 0–255 and 0–1. */
export function parseComputedColor(text: string): Rgba | null {
  const legacy = /^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/.exec(text.trim())
  const alphaOf = (value: string | undefined) => (value === undefined ? 1 : value.endsWith('%') ? Number.parseFloat(value) / 100 : Number.parseFloat(value))
  if (legacy) return [Number(legacy[1]), Number(legacy[2]), Number(legacy[3]), alphaOf(legacy[4])]
  const srgb = /^color\(srgb\s+([-\d.e]+)\s+([-\d.e]+)\s+([-\d.e]+)(?:\s*\/\s*([\d.]+%?))?\s*\)$/.exec(text.trim())
  if (srgb) return [Number(srgb[1]) * 255, Number(srgb[2]) * 255, Number(srgb[3]) * 255, alphaOf(srgb[4])]
  return null
}

/** `color` laid over the opaque `under`: opaque, its channels rounded. */
function over(color: Rgba, under: Rgba): Rgba {
  const a = color[3]
  const channel = (index: number) => Math.max(0, Math.min(255, Math.round(color[index] * a + under[index] * (1 - a))))
  return [channel(0), channel(1), channel(2), 1]
}

/** An opaque colour as `#rrggbb`. */
const hex = (color: Rgba) => `#${color.slice(0, 3).map((value) => value.toString(16).padStart(2, '0')).join('')}`

/**
 * Reads the host's skin from the root's theme variables, resolved by the browser (a probe element
 * takes each as its colour): the brand is the host's primary (the kit's brand when the host themes
 * it so), translucent colours are laid over the paper. A colour the browser does not resolve is left
 * out, and the engine keeps its own.
 */
export function readGridSkin(): GridSkin {
  const root = document.documentElement
  const theme = root.classList.contains('dark') ? 'dark' : 'light'
  const probe = document.createElement('span')
  probe.style.display = 'none'
  root.appendChild(probe)
  const resolve = (variable: string) => {
    probe.style.color = `var(${variable})`
    return parseComputedColor(getComputedStyle(probe).color)
  }
  try {
    const background = resolve('--background')
    const paper = over(background ?? [255, 255, 255, 1], [255, 255, 255, 1])
    const palette: GridPalette = {}
    for (const [key, variable] of SOURCES) {
      const color = key === 'paper' ? background : resolve(variable)
      if (color) palette[key] = hex(over(color, paper))
    }
    const primary = resolve('--primary')
    return { theme, brand: primary ? hex(over(primary, paper)) : null, palette }
  } finally {
    probe.remove()
  }
}

/**
 * The host's skin for the grid, read again when the host changes it: `applyTheme` writes the
 * tokens on the root's style with `data-color-scheme` and `data-brand`, and App.tsx sets `.dark`.
 */
export function useGridSkin(): GridSkin {
  const [skin, setSkin] = useState<GridSkin>(() =>
    typeof document === 'undefined' ? { theme: 'light', brand: null, palette: {} } : readGridSkin(),
  )
  useEffect(() => {
    const root = document.documentElement
    const sync = () => {
      const next = readGridSkin()
      setSkin((current) => (JSON.stringify(current) === JSON.stringify(next) ? current : next))
    }
    sync()
    const observer = new MutationObserver(sync)
    observer.observe(root, { attributes: true, attributeFilter: ['class', 'style', 'data-color-scheme', 'data-brand'] })
    return () => observer.disconnect()
  }, [])
  return skin
}
