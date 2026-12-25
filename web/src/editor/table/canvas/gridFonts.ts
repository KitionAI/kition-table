/**
 * The grid's faces on the page: the same files the engine shapes with (`resources.lock.json`; the engine
 * reads them itself, one by one, as
 * text needs them: `kition-table-fonts`, platform rule E9c), loaded as `FontFace`s under names of their
 * own, so a text op's `ctx.font` names exactly one face and the browser never picks another.
 *
 * Every face declares the whole weight range `100 900`, also the ones without a weight axis
 * (Droid Sans Fallback, Nanum Gothic): without it WebKit widens synthetic bold and Chromium
 * thickens it, and the page's widths stop matching the engine's. The first frame waits only for
 * Inter; the CJK and Hangul faces load when a band first uses them. Emoji are tiles the engine draws, so the
 * page never loads the emoji face.
 */
import { Face } from './displayList'

/** The CSS family of each face. `Mono` has no file in the package: its runs are not drawn. */
export const FAMILIES: Record<Face, string> = {
  [Face.Sans]: 'KitionTableSans',
  [Face.Fallback]: 'KitionTableFallback',
  [Face.Hangul]: 'KitionTableHangul',
  [Face.Mono]: 'KitionTableMono',
}

/** The path of each face's file among those the kit brings. */
const FILE_OF: Partial<Record<Face, string>> = {
  [Face.Sans]: 'fonts/inter/Inter-Variable.ttf',
  [Face.Fallback]: 'fonts/droid-sans-fallback/DroidSansFallbackFull.ttf',
  [Face.Hangul]: 'fonts/nanum-gothic/NanumGothic-Regular.ttf',
}

/**
 * Where the page reads a face's file: a function that answers the address of the file at a path among
 * those the kit brings, or the URL of a folder that has the files by their names.
 */
export type FontAddress = string | ((path: string) => Promise<string>)

/**
 * The faces the engine gets while the grid is shown (`KitEngine.onResources`): it leaves out the text of
 * a face it has not got yet, and each face it gets makes the bands stale.
 */
export type GridEngineFonts = {
  /** Calls `listener` each time the engine got a face; answers how to stop. */
  subscribe(listener: () => void): () => void
  /** Has the engine read every face now. */
  loadAll(): Promise<void>
}

/**
 * How the page's Canvas sets Inter's optical size (`opsz`), which the engine must measure with
 * (`gridOpticalSizing`; `OpticalSizing` in `kition-table-fonts`): `auto`, the font size clamped to
 * the axis (Chromium's Canvas, and CSS text everywhere), or `fixed-default`, the axis's default
 * (14) at every size (Playwright's WebKit Canvas on Linux, WebKitGTK by the same engine). The
 * grid's own text is 10 to 13 px, under the axis's floor, where both are the same; larger text
 * differs by up to 9 %.
 */
export type OpticalSizing = 'auto' | 'fixed-default'

/** The probe `canvasOpticalSizing` measures (the Rust test `the_pages_probe_tells_the_optical_sizings_apart` reads these three). */
export const OPSZ_PROBE = 'Quarterly planning review'
/** The probe's width per em in Inter at 400 and 14 px, as the engine measures it (the same in both settings). */
export const OPSZ_PROBE_EM = 12.1284
/**
 * The probe's width per em at 32 px over its width per em at 14 px: 0.910 when the optical size
 * follows the size, exactly 1 when it stays at the default; above this, the Canvas keeps it.
 */
export const OPSZ_FIXED_ABOVE = 0.955

/** What `canvasOpticalSizing` found: the setting, and the ratio and width it read (for the tests and a report). */
export type OpticalSizingProbe = { sizing: OpticalSizing; ratio: number; em: number; measured: boolean }

/** The probe's width per em at `size` px in `family`, on `ctx`. */
function probeEm(ctx: CanvasRenderingContext2D, family: string, size: number): number {
  ctx.font = `400 ${size}px ${family}`
  return ctx.measureText(OPSZ_PROBE).width / size
}

let probed: Promise<OpticalSizingProbe> | null = null

/**
 * Finds out, once per page, whether the page's Canvas sets Inter's optical size from the font size
 * (`auto`) or keeps its default (`fixed-default`): it measures `OPSZ_PROBE` in the grid's Inter at
 * 14 and 32 px (the axis's ends) and compares their widths per em. Call it once Inter is loaded
 * (`GridFonts.start`: `FontFace.load()` resolved and the face added to `document.fonts`). It does
 * not misfire while a face is loading: the probe's width at 14 px must be Inter's (within 3 %) for
 * the ratio to count; otherwise it waits for `document.fonts.ready` and a frame and measures again,
 * up to three times, and then answers `auto` (the engine's default) with `measured` false.
 */
export function canvasOpticalSizing(): Promise<OpticalSizingProbe> {
  probed ??= (async () => {
    const ctx = document.createElement('canvas').getContext('2d')
    if (!ctx || !('fonts' in document)) return { sizing: 'auto', ratio: 0, em: 0, measured: false }
    if ('fontKerning' in ctx) ctx.fontKerning = 'normal'
    const family = FAMILIES[Face.Sans]
    let last = { ratio: 0, em: 0 }
    for (let attempt = 0; attempt < 3; attempt += 1) {
      if (document.fonts.check(`400 14px ${family}`, OPSZ_PROBE)) {
        const em = probeEm(ctx, family, 14)
        const ratio = probeEm(ctx, family, 32) / em
        last = { ratio, em }
        if (Math.abs(em - OPSZ_PROBE_EM) <= 0.03 * OPSZ_PROBE_EM) return { sizing: ratio > OPSZ_FIXED_ABOVE ? 'fixed-default' : 'auto', ratio, em, measured: true }
      }
      await document.fonts.ready
      await new Promise((done) => requestAnimationFrame(() => done(undefined)))
    }
    return { sizing: 'auto', ...last, measured: false }
  })()
  return probed
}

export class GridFonts {
  /** The faces the engine gets, when the grid's source follows them. */
  engine: GridEngineFonts | null = null
  private readonly loaded = new Set<Face>()
  private readonly loading = new Map<Face, Promise<void>>()
  private readonly failed = new Set<Face>()

  /** `address` is where the faces' files are; `onLoad` runs when a lazy face arrives. */
  constructor(
    private readonly address: FontAddress,
    private readonly onLoad: (face: Face) => void,
  ) {}

  /** Loads Inter, which the first frame waits for. */
  async start(): Promise<void> {
    await this.load(Face.Sans)
  }

  /** Whether runs in `face` can be drawn now; asks for the face when it is not loaded yet. */
  ready(face: Face): boolean {
    if (this.loaded.has(face)) return true
    if (!this.loading.has(face) && !this.failed.has(face)) void this.load(face).then(() => this.onLoad(face), () => undefined)
    return false
  }

  /** Every face the package holds, loaded on the page and in the engine (the tests compare pixels only once all are in). */
  async all(): Promise<void> {
    await Promise.all([...[Face.Sans, Face.Fallback, Face.Hangul].map((face) => this.load(face)), this.engine?.loadAll()])
  }

  private load(face: Face): Promise<void> {
    const file = FILE_OF[face]
    if (!file) {
      this.failed.add(face)
      return Promise.reject(new Error(`no file for face ${face}`))
    }
    let pending = this.loading.get(face)
    if (!pending) {
      pending = (async () => {
        const url = new URL(typeof this.address === 'string' ? `${this.address}${file.slice(file.lastIndexOf('/') + 1)}` : await this.address(file))
        // Without its font the grid has no text: the error names the file, which the page shows in the grid's place.
        const response = await fetch(url).catch((error: unknown) => {
          throw new Error(`The grid's font ${url.href} could not be loaded: ${error instanceof Error ? error.message : String(error)}`)
        })
        if (!response.ok) throw new Error(`The grid's font ${url.href} could not be loaded: HTTP ${response.status}`)
        const font = new FontFace(FAMILIES[face], await response.arrayBuffer(), { weight: '100 900' })
        await font.load().catch((error: unknown) => {
          throw new Error(`The grid's font ${url.href} is not a font the page can read: ${error instanceof Error ? error.message : String(error)}`)
        })
        document.fonts.add(font)
        this.loaded.add(face)
      })()
      // A failed load is tried again only when asked again (the grid's Try again), never by a draw.
      pending.catch(() => {
        this.failed.add(face)
        this.loading.delete(face)
      })
      this.loading.set(face, pending)
    }
    return pending
  }
}
