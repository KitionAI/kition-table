/**
 * The grid on the page: a native scroll container (real scroll bars, trackpad inertia) over two
 * canvases fixed on the viewport. The content canvas plays the engine's display lists, band by
 * band, from a cache the view keeps filled around the viewport; the overlay canvas above it is for
 * what follows the pointer and the selection, so drawing them never repaints the content.
 *
 * - Scrolling only records the position; drawing happens in `requestAnimationFrame`.
 * - Bands come from the engine's `gridBands` (`GridSource`): at most one request on its way, at
 *   most `MAX_BANDS_PER_CALL` bands in it, the visible ones first, then one screen above and below
 *   and up to two ahead in the direction and speed of the scroll. A band not here yet is drawn as
 *   its skeleton (background and lines from the axes) until it arrives.
 * - When the view jumps more than a screen a frame (the scroll bar dragged), nothing near the
 *   viewport helps: the view asks, in one larger request (`MAX_BANDS_PER_JUMP`), for drafts of the
 *   bands of the viewport where the scroll will be at the first frame the answer can be drawn in
 *   (from the scroll's speed over the latest frames and how long the engine takes per band). A
 *   draft (`DRAFT`: text measured from advances, no emoji) is several times cheaper; once the view
 *   rests, the exact bands replace the drafts it shows.
 * - Resources (icon and emoji tiles, pictures) come with the bands, once per session
 *   (`GridResources.session`); the view decodes the pictures through its source (`image`), at most
 *   at the engine's thumbnail size, and announces them to `onImages`.
 * - The real `devicePixelRatio` (not rounded up); the canvases are `round(css * dpr)` device pixels
 *   and are rebuilt when it changes, which drops the emoji tiles and every band.
 * - A scroll extent beyond what a browser lays out is mapped onto `MAX_SCROLL_PX` proportionally.
 */
import { type Area, Axes, type AxesInput, bandKeys, keyId } from './axes'
import { decodeBatch, type ImageEntry } from './bandBatch'
import { BandCache } from './bandCache'
import { type BandKey, DRAFT, Layer } from './displayList'
import { unmovedBands } from './gridSync'
import { canvasOpticalSizing, GridFonts, type FontAddress, type GridEngineFonts, type OpticalSizing, type OpticalSizingProbe } from './gridFonts'
import type { OverlayStyle } from './overlay'
import { play } from './player'
import { GridResources } from './resources'
import type { GridRows } from './rows'

export const MAX_BANDS_PER_CALL = 2
/** The bands of one request when the view jumps (a predicted viewport and its margin). */
export const MAX_BANDS_PER_JUMP = 18
/** How many of the latest frames a jumping view's speed is fitted over. */
const JUMP_FIT_FRAMES = 6
/** How far a frame's time strays from an even beat (ms): a jumping view's prediction allows for it. */
const JUMP_JITTER_MS = 0.5

/**
 * A jumping view: its speed (px per ms), its frames' interval, how long the frames its speed was
 * fitted over span (ms), its latest frame's time, and where it will be `frames` frames on.
 */
type Jump = { v: number; frame: number; span: number; at: number; y: (frames: number) => number }
/** The tallest or widest scroll extent the view lays out; larger grids map onto it. */
export const MAX_SCROLL_PX = 15_000_000
/** Band requests failing in a row after which the page is told (`GridView.onFailure`). */
const FAILED_REQUESTS = 3
/** Scroll speed (CSS px per second) from which the view prefetches two screens ahead, not one. */
const FAST_SCROLL = 3000
/** How soon a moving view with nothing to fetch looks again (ms). */
const LOOK_AGAIN_MS = 50

/** The colors of a band not here yet, from the engine's theme. */
export type Skeleton = { background: string; line: string }

/** A group header of the arrangement (`gridAxes`' `groups`, in order; `GridRows.groupIndex` indexes them). */
export type GridGroup = { id: string; depth: number; collapsed: boolean }

export type GridOpened = {
  axes: AxesInput
  skeleton: Skeleton
  /** What each linear row is (`gridRows`), for hit testing and selection. */
  rows?: GridRows
  /** How the overlay draws (`gridAxes`' `overlay`). */
  overlay?: OverlayStyle
  /** The arrangement's group headers, for their ids. */
  groups?: GridGroup[]
}

/** What the view asks the engine (through `KitEngine.invoke`). */
export type GridSource = {
  /** The axes of the arrangement now (`gridOpen`). */
  open(): Promise<GridOpened>
  /**
   * `gridBands`: the bands `keys` of arrangement `epoch` at `dpr` (drafts when `draft`: text
   * measured from advances, no emoji; flagged `DRAFT`), with the resources page session `session`
   * does not hold yet, as one batch (`bandBatch.ts`).
   */
  bands(epoch: number, keys: BandKey[], dpr: number, session: number, draft: boolean): Promise<Uint8Array>
  /** A picture the bands show (its url, and its size as shown or 0), decoded; null when it cannot be. */
  image?(url: string, width: number, height: number): Promise<ImageBitmap | null>
  /** The faces the engine gets: each makes every band stale. */
  fonts?: GridEngineFonts
  /**
   * `gridOpticalSizing`: the engine measures the grid's text with the optical sizing the page's
   * Canvas draws with (`canvasOpticalSizing`); answers whether it changed (the layout is then made again).
   */
  opticalSizing?(sizing: OpticalSizing): Promise<boolean>
}

/** The timings a performance test reads (`window.__ktableGridStats` on the development page). */
export type GridStats = {
  /** One entry per content frame: when, how long playing took, whether a band was a skeleton or a draft. */
  frames: Array<{ at: number; playMs: number; skeleton: boolean; draft: boolean; bytes: number }>
  /** One entry per `gridBands` call: bands asked, round trip, bytes answered. */
  requests: Array<{ bands: number; ms: number; bytes: number }>
  /** When the first frame with every visible band's content was drawn (ms after the page's navigation started). */
  firstContent: number | null
  /**
   * Each band as it came into view (keyed by `keyId`, its first frame since `bands` was cleared):
   * whether it was here (`held`: drawn, exact or draft, not a skeleton), whether the view's
   * prefetch plan (`wanted`) named it in an earlier frame (`planned`), whether a `gridBands`
   * request had asked for it (`requested`), and how far the view moved in that frame (`moved`)
   * against how far beyond the viewport the plan of the frame before reached (`reach`), in CSS
   * px; `first` for the bands of the first frame. A performance test reads it to tell the prefetch
   * logic (deterministic) from how fast the bands came (the machine's speed).
   */
  bands: Map<string, { at: number; held: boolean; planned: boolean; requested: boolean; moved: number; reach: number; first: boolean }>
  /** The bands every frame's prefetch plan named, and the bands requests asked for, by `keyId` (for `bands`). */
  planned: Set<string>
  requested: Set<string>
}

type Region = { layer: 'body' | 'frozen' | 'rowHead' | 'header' | 'headerFrozen'; clip: Area; ox: number; oy: number }

export type GridViewOptions = {
  /** The address of a file the kit brings, by its path (`resourceAddress`). */
  fontAddress: FontAddress
  /** Keeps `GridStats` (the development page's performance hook). */
  stats?: boolean
}

export class GridView {
  readonly element: HTMLDivElement
  readonly scroller: HTMLDivElement
  readonly content: HTMLCanvasElement
  readonly overlay: HTMLCanvasElement
  readonly stats: GridStats | null
  readonly resources = new GridResources()
  readonly cache = new BandCache()
  private readonly spacer: HTMLDivElement
  private readonly fonts: GridFonts
  private axes: Axes | null = null
  private skeleton: Skeleton = { background: '#fff', line: '#e5e5e5' }
  private dpr = 1
  private width = 0
  private height = 0
  private scrollX = 0
  private scrollY = 0
  private velocity = 0
  /** Where the latest frame was, and how far its prefetch plan reached (for `GridStats.bands`). */
  private frameY = 0
  private frameReach = 0
  private lastScroll = { y: 0, at: 0 }
  /** The latest scroll positions with their frames' times (for predicting a jumping view). */
  private samples: Array<{ y: number; at: number }> = []
  /** How long the engine takes per draft band, and per request beside the bands (ms; the first smoothed). */
  private perDraft = 0.8
  private readonly perRequest = 2
  private frame = 0
  private inFlight = false
  private received = 0
  private destroyed = false
  /** The timer of `lookAgain`. */
  private again = 0
  private overlayPainter: ((ctx: CanvasRenderingContext2D, dpr: number) => void) | null = null
  private readonly cleanup: Array<() => void> = []
  private readonly axesListeners = new Set<(opened: GridOpened) => void>()
  private readonly frameListeners = new Set<() => void>()
  private readonly imageListeners = new Set<(images: ImageEntry[]) => void>()
  private readonly failureListeners = new Set<(error: unknown) => void>()
  /** Band requests that failed in a row (not counting an arrangement laid out meanwhile). */
  private failedRequests = 0
  /** The pictures asked for (decoded or not), by image key. */
  private readonly pictures = new Set<number>()
  /** What the latest `open` answered. */
  opened: GridOpened | null = null
  /** How the page's Canvas sets Inter's optical size, as `open` found it (the engine measures with the same). */
  textSizing: OpticalSizingProbe | null = null
  /** How many times the overlay canvas was drawn (the interaction tests count redraws). */
  overlayDraws = 0

  constructor(
    host: HTMLElement,
    private readonly source: GridSource,
    options: GridViewOptions,
  ) {
    this.stats = options.stats ? { frames: [], requests: [], firstContent: null, bands: new Map(), planned: new Set(), requested: new Set() } : null
    this.fonts = new GridFonts(options.fontAddress, () => this.invalidate())
    const engineFonts = source.fonts
    if (engineFonts) {
      this.fonts.engine = engineFonts
      // The engine lays text out again with the face it got: every band is fetched again.
      this.cleanup.push(
        engineFonts.subscribe(() => {
          this.cache.markStale(() => true)
          this.invalidate()
        }),
      )
    }
    this.element = document.createElement('div')
    this.element.style.cssText = 'position:relative;width:100%;height:100%;overflow:hidden'
    this.scroller = document.createElement('div')
    this.scroller.dataset.ktableGridStage = 'true'
    this.scroller.style.cssText = 'position:absolute;inset:0;overflow:auto;overscroll-behavior:contain'
    this.spacer = document.createElement('div')
    this.spacer.style.cssText = 'width:1px;height:1px'
    this.scroller.append(this.spacer)
    this.content = document.createElement('canvas')
    this.content.dataset.ktableGridContent = 'true'
    this.overlay = document.createElement('canvas')
    this.overlay.dataset.ktableGridOverlay = 'true'
    for (const canvas of [this.content, this.overlay]) canvas.style.cssText = 'position:absolute;left:0;top:0;pointer-events:none'
    // The scroll container lies over the canvases (it is transparent, and they take no pointer
    // events), so an overlay scroll bar is drawn over the grid, not under it.
    this.element.append(this.content, this.overlay, this.scroller)
    host.append(this.element)

    const onScroll = () => this.onScroll()
    this.scroller.addEventListener('scroll', onScroll, { passive: true })
    this.cleanup.push(() => this.scroller.removeEventListener('scroll', onScroll))
    const resize = new ResizeObserver(() => this.resize())
    resize.observe(this.scroller)
    this.cleanup.push(() => resize.disconnect())
    this.watchDpr()
  }

  /**
   * Loads Inter and the axes, then draws. Once Inter is loaded the page finds out how its Canvas
   * sets Inter's optical size (`canvasOpticalSizing`) and tells the engine when it is not the
   * engine's default (`auto`), before any band is asked for; the axes are then laid out again.
   */
  async open(): Promise<void> {
    const sizing = this.fonts.start().then(() => canvasOpticalSizing())
    const [opened, probe] = await Promise.all([this.source.open(), sizing])
    this.textSizing = probe
    const changed = probe.sizing !== 'auto' && this.source.opticalSizing ? await this.source.opticalSizing(probe.sizing) : false
    this.setAxes(changed ? await this.source.open() : opened)
  }

  /** Arranges and lays out again (the source's state changed: collapsed groups, an edit). */
  async reopen(): Promise<void> {
    this.setAxes(await this.source.open())
  }

  /**
   * New axes: a new arrangement, or the same one drawn otherwise (`redrawn`). The bands laid out
   * before go, but those whose rows and columns are where they were stay drawn, and take the
   * pointer, until their new lists come: another person's or an agent's edit takes no click.
   */
  setAxes(opened: GridOpened, redrawn = false) {
    const axes = new Axes(opened.axes)
    const before = this.axes && this.opened
    // In another theme the old lists have the old colours.
    const themed = opened.skeleton.background !== this.skeleton.background || opened.skeleton.line !== this.skeleton.line
    const unmoved = before && !themed ? unmovedBands({ ...before, axes: this.axes! }, { ...opened, axes }) : undefined
    this.axes = axes
    this.opened = opened
    this.skeleton = opened.skeleton
    this.cache.keepEpoch(redrawn ? null : axes.epoch, unmoved)
    for (const listener of this.axesListeners) listener(opened)
    this.resize()
  }

  /** Calls `listener` with every new layout (`setAxes`); answers how to stop. */
  onAxes(listener: (opened: GridOpened) => void): () => void {
    this.axesListeners.add(listener)
    return () => this.axesListeners.delete(listener)
  }

  /** Calls `listener` after every content frame (a scroll, a band arrived, a resize); answers how to stop. */
  onFrame(listener: () => void): () => void {
    this.frameListeners.add(listener)
    return () => this.frameListeners.delete(listener)
  }

  /**
   * Calls `listener` with the error when the engine keeps failing to draw the grid's bands
   * (`FAILED_REQUESTS` requests in a row), and with null once a request succeeds again; answers how
   * to stop. The page shows the error rather than an empty grid.
   */
  onFailure(listener: (error: unknown) => void): () => void {
    this.failureListeners.add(listener)
    return () => this.failureListeners.delete(listener)
  }

  /** Decodes the pictures the bands show (once each) and draws again as each one comes. */
  private loadImages(entries: ImageEntry[]) {
    const decode = this.source.image?.bind(this.source)
    if (!decode) return
    for (const entry of entries) {
      if (this.pictures.has(entry.key) || this.resources.image(entry.key)) continue
      this.pictures.add(entry.key)
      decode(entry.url, entry.width, entry.height)
        .then((image) => {
          if (!image || this.destroyed) return
          this.resources.setImage(entry.key, image)
          this.invalidate()
        })
        .catch(() => undefined)
    }
  }

  /** Calls `listener` with the attachment pictures each batch of bands shows; answers how to stop. */
  onImages(listener: (images: ImageEntry[]) => void): () => void {
    this.imageListeners.add(listener)
    return () => this.imageListeners.delete(listener)
  }

  /** Scrolls by (`dx`, `dy`) document pixels. */
  scrollBy(dx: number, dy: number) {
    const map = this.scrollMap()
    this.scroller.scrollLeft += dx / map.x
    this.scroller.scrollTop += dy / map.y
    this.onScroll()
  }

  /** Draws the overlay again (the selection or the hover changed); the content is not touched. */
  redrawOverlay() {
    this.drawOverlay()
  }

  /** Every face loaded, on the page and in the engine (the tests compare pixels only then). */
  async allFonts(): Promise<void> {
    await this.fonts.all()
    this.cache.markStale(() => true)
    this.invalidate()
  }

  /** What the overlay canvas shows; it is redrawn without touching the content. */
  setOverlay(painter: ((ctx: CanvasRenderingContext2D, dpr: number) => void) | null) {
    this.overlayPainter = painter
    this.drawOverlay()
  }

  /** Scrolls the document point (`x`, `y`) of the scrolling area to the viewport's top left. */
  scrollTo(x: number, y: number) {
    const map = this.scrollMap()
    this.scroller.scrollLeft = x / map.x
    this.scroller.scrollTop = y / map.y
    this.onScroll()
  }

  /** Whether every band the viewport shows is here, exact (no skeleton, no draft). */
  complete(): boolean {
    return this.needed().every((key) => this.exact(key))
  }

  /** Whether the exact band of `key` is here (not missing, not a draft). */
  private exact(key: BandKey): boolean {
    const list = this.cache.peek(key)
    return !!list && (list.header.flags & DRAFT) === 0
  }

  /** Whether a `gridBands` request is on its way (the view fetches bands one request at a time). */
  get fetching(): boolean {
    return this.inFlight
  }

  /** The bands the viewport shows now (header strips first). */
  neededKeys(): BandKey[] {
    return this.needed()
  }

  get viewport(): { scrollX: number; scrollY: number; width: number; height: number; dpr: number } {
    return { scrollX: this.scrollX, scrollY: this.scrollY, width: this.width, height: this.height, dpr: this.dpr }
  }

  get currentAxes(): Axes | null {
    return this.axes
  }

  /** Draws again (a face loaded, a resource arrived). */
  invalidate() {
    if (!this.frame && !this.destroyed) this.frame = requestAnimationFrame((at) => this.draw(at))
  }

  destroy() {
    this.destroyed = true
    if (this.frame) cancelAnimationFrame(this.frame)
    if (this.again) clearTimeout(this.again)
    for (const undo of this.cleanup) undo()
    this.element.remove()
  }

  private watchDpr() {
    const media = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`)
    const changed = () => {
      media.removeEventListener('change', changed)
      this.resources.dropTiles()
      this.cache.clear()
      this.resize()
      this.watchDpr()
    }
    media.addEventListener('change', changed)
    this.cleanup.push(() => media.removeEventListener('change', changed))
  }

  /** CSS px of document per CSS px of scroll position (1 unless the grid exceeds `MAX_SCROLL_PX`). */
  private scrollMap(): { x: number; y: number } {
    const axes = this.axes
    if (!axes) return { x: 1, y: 1 }
    const scale = (total: number, view: number) => {
      const shown = Math.min(total, MAX_SCROLL_PX)
      return shown > view && total > shown ? (total - view) / (shown - view) : 1
    }
    return { x: scale(axes.width, this.width), y: scale(axes.height, this.height) }
  }

  private resize() {
    if (this.destroyed) return
    this.dpr = window.devicePixelRatio || 1
    this.width = this.scroller.clientWidth
    this.height = this.scroller.clientHeight
    for (const canvas of [this.content, this.overlay]) {
      const w = Math.round(this.width * this.dpr)
      const h = Math.round(this.height * this.dpr)
      if (canvas.width !== w) canvas.width = w
      if (canvas.height !== h) canvas.height = h
      canvas.style.width = `${this.width}px`
      canvas.style.height = `${this.height}px`
    }
    if (this.axes) {
      this.spacer.style.width = `${Math.min(this.axes.width, MAX_SCROLL_PX)}px`
      this.spacer.style.height = `${Math.min(this.axes.height, MAX_SCROLL_PX)}px`
    }
    this.onScroll()
    this.drawOverlay()
  }

  private onScroll() {
    const map = this.scrollMap()
    // The canvas origin sits on a device pixel: scroll positions go to whole device pixels.
    const quantize = (v: number) => Math.round(v * this.dpr) / this.dpr
    const y = quantize(this.scroller.scrollTop * map.y)
    const now = performance.now()
    // The frame's time (scroll events run in a frame's rendering steps), else now.
    const timeline = document.timeline?.currentTime
    const frameAt = typeof timeline === 'number' ? timeline : now
    const last = this.samples[this.samples.length - 1]
    if (last && last.at === frameAt) last.y = y
    else if (!last || last.y !== y) this.samples.push({ y, at: frameAt })
    while (this.samples.length > 24 || (this.samples.length > 1 && frameAt - this.samples[0].at > 200)) this.samples.shift()
    const dt = now - this.lastScroll.at
    if (dt > 0 && dt < 250) this.velocity = ((y - this.lastScroll.y) / dt) * 1000
    else if (dt >= 250) this.velocity = 0
    this.lastScroll = { y, at: now }
    this.scrollX = quantize(this.scroller.scrollLeft * map.x)
    this.scrollY = y
    this.invalidate()
  }

  /** The screen regions of the layers and the document point at each one's canvas origin. */
  private regions(axes: Axes): Region[] {
    const { width: w, height: h, scrollX: sx, scrollY: sy } = this
    const { rowHeadWidth: head, bodyLeft, headerHeight: top } = axes
    const regions: Region[] = [
      { layer: 'body', clip: { x: bodyLeft, y: top, width: w - bodyLeft, height: h - top }, ox: sx, oy: sy },
      { layer: 'rowHead', clip: { x: 0, y: top, width: head, height: h - top }, ox: 0, oy: sy },
      { layer: 'header', clip: { x: bodyLeft, y: 0, width: w - bodyLeft, height: top }, ox: sx, oy: 0 },
      { layer: 'headerFrozen', clip: { x: 0, y: 0, width: bodyLeft, height: top }, ox: 0, oy: 0 },
    ]
    if (axes.frozenWidth > 0) regions.splice(1, 0, { layer: 'frozen', clip: { x: head, y: top, width: axes.frozenWidth, height: h - top }, ox: 0, oy: sy })
    return regions
  }

  /** The bands of the document rows `top`..`bottom` and the scrolling xs `left`..`right`. */
  private keysFor(axes: Axes, top: number, bottom: number, left: number, right: number): BandKey[] {
    const keys: BandKey[] = [{ layer: Layer.HeaderFrozen, colBand: 0, rowBand: 0 }]
    const firstStrip = Math.max(0, Math.floor((left - axes.bodyLeft) / axes.bandWidth))
    const lastStrip = Math.min(axes.colBands - 1, Math.floor((right - axes.bodyLeft) / axes.bandWidth))
    for (let colBand = firstStrip; colBand <= lastStrip; colBand += 1) keys.push({ layer: Layer.Header, colBand, rowBand: 0 })
    return keys.concat(bandKeys(axes, top, bottom, left, right))
  }

  /** The bands the viewport shows now. */
  private needed(): BandKey[] {
    const axes = this.axes
    if (!axes) return []
    const top = this.scrollY + axes.headerHeight
    const left = this.scrollX + axes.bodyLeft
    return this.keysFor(axes, top, this.scrollY + this.height, left, this.scrollX + this.width)
  }

  /** How far beyond the viewport the prefetch reaches in the direction of the scroll (CSS px). */
  private reach(axes: Axes): number {
    const screen = Math.max(1, this.height - axes.headerHeight)
    return screen * (Math.abs(this.velocity) > FAST_SCROLL ? 2 : 1)
  }

  /** The bands to fetch next: the visible ones missing, then the prefetch, nearest first. */
  private wanted(): BandKey[] {
    const axes = this.axes
    if (!axes) return []
    const screen = Math.max(1, this.height - axes.headerHeight)
    const reach = this.reach(axes)
    const down = this.velocity >= 0
    const top = this.scrollY + axes.headerHeight
    const bottom = this.scrollY + this.height
    const left = this.scrollX + axes.bodyLeft
    const right = this.scrollX + this.width
    const viewWidth = Math.max(1, right - left)
    const order = [
      this.keysFor(axes, top, bottom, left, right),
      down ? this.keysFor(axes, bottom, bottom + reach, left, right) : this.keysFor(axes, top - reach, top, left, right),
      down ? this.keysFor(axes, top - screen, top, left, right) : this.keysFor(axes, bottom, bottom + screen, left, right),
      this.keysFor(axes, top, bottom, right, right + viewWidth),
      this.keysFor(axes, top, bottom, left - viewWidth, left),
    ]
    const seen = new Set<string>()
    const out: BandKey[] = []
    for (const keys of order)
      for (const key of keys) {
        const id = keyId(key)
        if (seen.has(id) || this.exact(key)) continue
        seen.add(id)
        out.push(key)
      }
    return out
  }

  /**
   * How a jumping view moves, when it moves more than a screen a frame (null otherwise). The
   * position a frame shows was set in the frame before it, so the latest positions are fitted
   * against the time of the frame before (speed and offset); the frames' beat is the mean of the
   * latest 200 ms of frame intervals (a longer beat evens out each frame's uneven time). Without
   * a steady fit (too few frames, a leap after another motion, frames out of step) the speed
   * between the latest two frames stands in.
   */
  private jump(axes: Axes): Jump | null {
    const samples = this.samples
    const latest = samples[samples.length - 1]
    const previous = samples[samples.length - 2]
    if (!latest || !previous) return null
    const gaps = samples.slice(1).map((sample, index) => sample.at - samples[index].at)
    const middle = [...gaps].sort((a, b) => a - b)[gaps.length >> 1]
    const even = gaps.filter((gap) => gap < 1.5 * middle)
    const frame = even.reduce((sum, gap) => sum + gap, 0) / Math.max(1, even.length)
    // A frame went by without a scroll: the view rests.
    if (!(frame > 0) || performance.now() - latest.at > 1.5 * frame) return null
    const screen = this.height - axes.headerHeight
    // (time of the frame before, position) for the latest frames: the frame before is the sample
    // before when the two are a beat apart, else a beat back (a frame that did not scroll).
    const pairs: Array<[number, number]> = []
    for (let i = samples.length - 1; i >= 0 && pairs.length < JUMP_FIT_FRAMES; i -= 1) {
      const before = samples[i - 1]
      const follows = before !== undefined && samples[i].at - before.at < 1.5 * frame
      pairs.push([follows ? before.at : samples[i].at - frame, samples[i].y])
      if (!follows) break
    }
    if (pairs.length >= 2) {
      const meanAt = pairs.reduce((sum, [at]) => sum + at, 0) / pairs.length
      const meanY = pairs.reduce((sum, [, y]) => sum + y, 0) / pairs.length
      let covariance = 0
      let variance = 0
      for (const [at, y] of pairs) {
        covariance += (at - meanAt) * (y - meanY)
        variance += (at - meanAt) ** 2
      }
      const v = covariance / variance
      const steady = pairs.every(([at, y]) => Math.abs(meanY + v * (at - meanAt) - y) <= (Math.abs(v) * frame) / 4)
      if (Number.isFinite(v) && steady) {
        if (Math.abs(v) * frame <= screen) return null
        const span = pairs[0][0] - pairs[pairs.length - 1][0]
        return { v, frame, span, at: latest.at, y: (frames) => meanY + v * (latest.at + (frames - 1) * frame - meanAt) }
      }
    }
    const v = (latest.y - previous.y) / (latest.at - previous.at)
    if (!Number.isFinite(v) || Math.abs(v) * frame <= screen) return null
    return { v, frame, span: latest.at - previous.at, at: latest.at, y: (frames) => latest.y + v * frames * frame }
  }

  /**
   * The missing bands of the viewport where a jumping view will be at the first frame after an
   * answer can arrive, with a margin for the frames' uneven timing (a scroll position follows its
   * frame's time).
   */
  private predicted(axes: Axes, jump: Jump): BandKey[] {
    const maxY = Math.max(0, axes.height - this.height)
    const left = this.scrollX + axes.bodyLeft
    const right = this.scrollX + this.width
    // The margin: a frame's uneven time, and the speed's own error carried `frames` frames on
    // (larger when the speed was fitted over few frames).
    const margin = (frames: number) => Math.abs(jump.v) * JUMP_JITTER_MS * (1 + (frames * jump.frame) / Math.max(jump.span, jump.frame))
    // The missing bands around the viewport `frames` frames on, the nearest its middle first (a
    // request too long leaves out the margin's far ends).
    const keysAt = (frames: number) => {
      const y = Math.min(maxY, Math.max(0, jump.y(frames)))
      const around = margin(frames)
      const middle = y + (axes.headerHeight + this.height) / 2
      const distance = (key: BandKey) => {
        const area = axes.bandArea(key)
        return Math.abs(area.y + area.height / 2 - middle)
      }
      return this.keysFor(axes, y + axes.headerHeight - around, y + this.height + around, left, right)
        .filter((key) => key.layer !== Layer.Header && key.layer !== Layer.HeaderFrozen)
        .filter((key) => !this.cache.has(key))
        .sort((a, b) => distance(a) - distance(b))
    }
    // The frame the answer can be drawn in depends on how many bands it holds: settle it twice.
    let frames = 1
    let keys = keysAt(frames)
    for (let pass = 0; pass < 2; pass += 1) {
      // When it arrives, with room for a slower answer than the latest ones (a late answer misses its frame).
      const takes = this.perRequest + Math.min(keys.length, MAX_BANDS_PER_JUMP) * this.perDraft
      const arrives = performance.now() + takes * 1.15 + 1
      frames = Math.max(1, Math.ceil((arrives - jump.at) / jump.frame))
      keys = keysAt(frames)
    }
    return keys.slice(0, MAX_BANDS_PER_JUMP)
  }

  /** Whether the view moved more than a screen in its latest frame, just now (a jump whose speed is not known yet). */
  private leaping(axes: Axes): boolean {
    const [before, latest] = this.samples.slice(-2)
    if (!before || !latest) return false
    const beat = latest.at - before.at
    return performance.now() - latest.at < 1.5 * Math.min(beat, 17) && Math.abs(latest.y - before.y) > this.height - axes.headerHeight
  }

  private request() {
    const axes = this.axes
    if (!axes || this.inFlight || this.destroyed) return
    const jump = this.jump(axes)
    // A leap with no speed yet: drafts of where it is now, cheap if it moves on, and shown at
    // once if it rests (the exact bands follow).
    const leap = !jump && this.leaping(axes)
    const keys = jump
      ? this.predicted(axes, jump)
      : leap
        ? this.needed()
            .filter((key) => !this.cache.has(key))
            .slice(0, MAX_BANDS_PER_JUMP)
        : this.wanted().slice(0, MAX_BANDS_PER_CALL)
    if (!keys.length) {
      // Nothing to fetch while the view moves (drafts are here): look again until it rests and
      // asks for the exact bands, since no answer or scroll may come to draw again.
      if (jump || leap) this.lookAgain()
      return
    }
    const draft = jump !== null || leap
    if (this.stats) for (const key of keys) this.stats.requested.add(keyId(key))
    this.inFlight = true
    const dpr = this.dpr
    const epoch = axes.epoch
    const started = performance.now()
    const session = this.resources.session
    this.source
      .bands(epoch, keys, dpr, session, draft)
      .then((bytes) => {
        const ms = performance.now() - started
        const batch = decodeBatch(bytes)
        if (this.failedRequests >= FAILED_REQUESTS) for (const listener of this.failureListeners) listener(null)
        this.failedRequests = 0
        this.stats?.requests.push({ bands: keys.length, ms, bytes: batch.bytes })
        if (draft) this.perDraft = 0.7 * this.perDraft + 0.3 * Math.max(0.1, (ms - this.perRequest) / keys.length)
        this.received += batch.bytes
        const resources = batch.resources
        if (resources) {
          // Tiles are keyed by the ratio the page asked for (the table holds it as an f32). A
          // ratio changed meanwhile, or a session renewed, gets them again in its own session.
          if (dpr === this.dpr && session === this.resources.session) {
            for (const tile of resources.icons) this.resources.addIcon(tile, dpr)
            for (const tile of resources.emoji) this.resources.addEmoji(tile, dpr)
          }
          if (resources.images.length) {
            this.loadImages(resources.images)
            for (const listener of this.imageListeners) listener(resources.images)
          }
        }
        const keep = new Set(this.needed().map(keyId))
        for (const list of batch.bands) {
          if (!this.axes || list.header.epoch !== this.axes.epoch) continue
          // A draft never takes an exact band's place.
          if ((list.header.flags & DRAFT) !== 0 && this.exact(list.header.key)) continue
          this.cache.put(list, keep)
        }
      })
      .catch((error: unknown) => {
        // What the engine sent may not be here: ask for everything again.
        this.resources.renewSession()
        // The engine laid out a newer arrangement meanwhile (its axes are on their way): expected.
        if (!/is laid out for arrangement/.test(String(error))) {
          console.error('grid: gridBands failed', error)
          this.failedRequests += 1
          if (this.failedRequests >= FAILED_REQUESTS) for (const listener of this.failureListeners) listener(error)
        }
      })
      .finally(() => {
        this.inFlight = false
        this.invalidate()
        this.request()
      })
  }

  /** Draws again (and so asks again) in a moment, once. */
  private lookAgain() {
    if (this.again || this.destroyed) return
    this.again = window.setTimeout(() => {
      this.again = 0
      this.invalidate()
    }, LOOK_AGAIN_MS)
  }

  private draw(at: number) {
    this.frame = 0
    const axes = this.axes
    const ctx = this.content.getContext('2d')
    if (!axes || !ctx) return
    const started = performance.now()
    const dpr = this.dpr
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.fillStyle = this.skeleton.background
    ctx.fillRect(0, 0, this.content.width, this.content.height)
    let skeleton = false
    let draft = false
    const needed = this.needed()
    for (const region of this.regions(axes)) {
      const clip = region.clip
      if (clip.width <= 0 || clip.height <= 0) continue
      ctx.save()
      ctx.beginPath()
      const x0 = Math.round(clip.x * dpr)
      const y0 = Math.round(clip.y * dpr)
      ctx.rect(x0, y0, Math.round((clip.x + clip.width) * dpr) - x0, Math.round((clip.y + clip.height) * dpr) - y0)
      ctx.clip()
      for (const key of needed) {
        if (regionOf(key.layer) !== region.layer) continue
        const list = this.cache.get(key)
        if (list) {
          if ((list.header.flags & DRAFT) !== 0) draft = true
          play({ ctx, x: region.ox, y: region.oy, dpr }, list, this.resources, this.fonts)
        } else {
          skeleton = true
          this.drawSkeleton(ctx, axes, key, region.ox, region.oy)
        }
      }
      ctx.restore()
    }
    const playMs = performance.now() - started
    if (this.stats) {
      this.stats.frames.push({ at, playMs, skeleton, draft, bytes: this.received })
      if (!skeleton && !draft && this.stats.firstContent === null) this.stats.firstContent = performance.now()
      this.trackBands(axes, at, needed)
    }
    this.received = 0
    this.request()
    // The overlay follows the scroll and the row head controls of the bands that arrived.
    this.drawOverlay()
    for (const listener of this.frameListeners) listener()
  }

  /**
   * For `GridStats.bands`: the bands that came into view in this frame, whether they were here,
   * planned or requested, and the prefetch plan from where the view is now (only with stats).
   */
  private trackBands(axes: Axes, at: number, needed: BandKey[]) {
    const stats = this.stats
    if (!stats) return
    const first = stats.bands.size === 0
    const moved = first ? 0 : Math.abs(this.scrollY - this.frameY)
    for (const key of needed) {
      const id = keyId(key)
      if (stats.bands.has(id)) continue
      stats.bands.set(id, { at, held: this.cache.peek(key) !== undefined, planned: stats.planned.has(id), requested: stats.requested.has(id), moved, reach: this.frameReach, first })
    }
    for (const key of this.wanted()) stats.planned.add(keyId(key))
    this.frameY = this.scrollY
    this.frameReach = this.reach(axes)
  }

  /** A band not here yet: its background and lines, from the axes. */
  private drawSkeleton(ctx: CanvasRenderingContext2D, axes: Axes, key: BandKey, ox: number, oy: number) {
    const area = axes.bandArea(key)
    const dpr = this.dpr
    const x0 = Math.round((area.x - ox) * dpr)
    const y0 = Math.round((area.y - oy) * dpr)
    const x1 = Math.round((area.x + area.width - ox) * dpr)
    const y1 = Math.round((area.y + area.height - oy) * dpr)
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.fillStyle = this.skeleton.background
    ctx.fillRect(x0, y0, x1 - x0, y1 - y0)
    ctx.fillStyle = this.skeleton.line
    if (key.layer !== Layer.Header && key.layer !== Layer.HeaderFrozen) {
      const first = key.rowBand * axes.bandRows
      const last = Math.min(axes.rows, first + axes.bandRows)
      for (let row = first; row < last; row += 1) {
        const bottom = axes.rowTop(row + 1)
        ctx.fillRect(x0, Math.floor((bottom - 0.5 - oy) * dpr + 1e-4), x1 - x0, 1)
      }
    }
    for (const column of axes.columns) {
      const edge = column.x + column.width
      if (edge > area.x && edge <= area.x + area.width) ctx.fillRect(Math.floor((edge - 0.5 - ox) * dpr + 1e-4), y0, 1, y1 - y0)
    }
  }

  private drawOverlay() {
    const ctx = this.overlay.getContext('2d')
    if (!ctx) return
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.clearRect(0, 0, this.overlay.width, this.overlay.height)
    this.overlayDraws += 1
    this.overlayPainter?.(ctx, this.dpr)
  }
}

function regionOf(layer: Layer): Region['layer'] {
  switch (layer) {
    case Layer.Body:
      return 'body'
    case Layer.Frozen:
      return 'frozen'
    case Layer.RowHead:
      return 'rowHead'
    case Layer.Header:
      return 'header'
    default:
      return 'headerFrozen'
  }
}
