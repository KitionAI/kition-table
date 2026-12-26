// The editor's flow in a real browser, through the development host: node tests/flow.mjs [chromium|webkit]
// Starts the Vite dev server itself, opens fixtures the built engine makes (public/engine) in
// dev.html, and prints PASS or FAIL per step. The steps check the engine commands the editor
// sends, read from the editor's engine worker (every `execute` it is sent, with its answer, and how many records each arrangement's
// axis shows) and from the engine's state (`ai.run`). The grid is the engine's:
// it draws bands the engine lays out, so its text is read from the canvas's `fillText` calls.
// FLOW_ONLY=<regex> runs only the tests whose names match; FLOW_SHOTS=<folder> keeps a screenshot of each failure.
import fs from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'

// Fixtures: the gate's two-task table (Title, Score, Received At, a view "All tasks"), and the
// same table with 1,137 records.
const engineDir = new URL('../public/engine/', import.meta.url)
const sdk = await import(new URL('kition_table_kit.js', engineDir).href)
await sdk.default({ module_or_path: fs.readFileSync(new URL('kition_table_kit_bg.wasm', engineDir)) })
function fixture(name, count) {
  const doc = sdk.TableDocument.create(name, 0, 0)
  const call = (method, params = {}) => {
    const answer = JSON.parse(doc.call(method, JSON.stringify(params)))
    if (answer.error) throw new Error(`${method}: ${JSON.stringify(answer.error)}`)
    return answer.result
  }
  const table = call('file.get').tables[0]
  call('table.set', { tableId: table.id, title: 'Tasks' })
  call('tableView.set', { tableId: table.id, viewId: table.views[0].id, title: 'All tasks' })
  for (const field of table.fields.filter((field) => !field.isPrimary)) call('field.delete', { tableId: table.id, fieldId: field.id })
  call('field.add', { tableId: table.id, title: 'Score', kind: 'rating', options: { max: 5, icon: 'star' } })
  call('field.add', { tableId: table.id, title: 'Received At', kind: 'datetime' })
  call('record.add', { tableId: table.id, values: { title: 'Phase 2 wrap', score: 4, received_at: '2026-07-23T04:14:47Z' } })
  call('record.add', { tableId: table.id, values: { title: 'Phase 3 deferred', score: 0, received_at: '2026-07-24T05:15:48Z' } })
  for (let index = 2; index < count; index += 1) call('record.add', { tableId: table.id, values: { title: `Message ${String(index + 1).padStart(4, '0')}`, score: index % 6 } })
  doc.markSaved()
  const bytes = Buffer.from(doc.save()).toString('base64')
  doc.free()
  return bytes
}
const SMALL = fixture('Tasks.ktable', 2)
// Two tables and a dashboard, for the views a host opens at: { tables: [ids], dashboard: id, bytes }.
function viewsFixture() {
  const doc = sdk.TableDocument.create('Base.ktable', 0, 0)
  const call = (method, params = {}) => {
    const answer = JSON.parse(doc.call(method, JSON.stringify(params)))
    if (answer.error) throw new Error(`${method}: ${JSON.stringify(answer.error)}`)
    return answer.result
  }
  const first = call('file.get').tables[0]
  call('table.set', { tableId: first.id, title: 'Tasks' })
  call('record.add', { tableId: first.id, values: { title: 'Phase 2 wrap' } })
  const second = call('table.add', { title: 'People' })
  call('dashboard.set', { dashboardId: 'overview', title: 'Overview', sourceTable: first.id, layout: [], widgets: [] })
  doc.markSaved()
  const bytes = Buffer.from(doc.save()).toString('base64')
  doc.free()
  return { tables: [first.id, second.id], dashboard: 'overview', bytes }
}
const VIEWS = viewsFixture()
// A table shown as a gallery of three records, and the pictures the test adds to them as their
// covers (attachments are assets the host keeps, so they go in through the editor): an SVG, a GIF
// (a green first frame, a magenta second) and a HEIC (the engine's tests' 32 x 16 picture, its left
// half red, its right half blue).
function coversFixture() {
  const doc = sdk.TableDocument.create('Covers.ktable', 0, 0)
  const call = (method, params = {}) => {
    const answer = JSON.parse(doc.call(method, JSON.stringify(params)))
    if (answer.error) throw new Error(`${method}: ${JSON.stringify(answer.error)}`)
    return answer.result
  }
  const table = call('file.get').tables[0]
  call('tableView.set', { tableId: table.id, viewId: table.views[0].id, title: 'Covers', kind: 'gallery' })
  const files = call('field.add', { tableId: table.id, title: 'Files', kind: 'attachment' })
  const picture = (name, mimeType, bytes) => ({ name, mimeType, buffer: Buffer.from(bytes) })
  const svg = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><rect width='40' height='20' fill='rgb(40,170,60)'/></svg>"
  // An 8 x 4 GIF of two frames over a 4-color table; its LZW data sends a clear code (4) before
  // every pixel, so the codes stay 3 bits wide.
  const frame = (index) => {
    const codes = Array.from({ length: 32 }, () => [4, index]).flat().concat(5)
    const bytes = []
    let bits = 0
    let filled = 0
    for (const code of codes) {
      bits |= code << filled
      filled += 3
      for (; filled >= 8; filled -= 8, bits >>= 8) bytes.push(bits & 255)
    }
    if (filled) bytes.push(bits & 255)
    return [0x21, 0xf9, 4, 0, 10, 0, 0, 0, 0x2c, 0, 0, 0, 0, 8, 0, 4, 0, 0, 2, bytes.length, ...bytes, 0]
  }
  const gif = [...Buffer.from('GIF89a'), 8, 0, 4, 0, 0xf1, 0, 0, 40, 170, 60, 200, 20, 200, 0, 0, 0, 0, 0, 0, ...frame(0), ...frame(1), 0x3b]
  const heic = fs.readFileSync(new URL('../../crates/view/display/testdata/split.heic', import.meta.url))
  const pictures = [picture('drawn.svg', 'image/svg+xml', svg), picture('moving.gif', 'image/gif', gif), picture('photo.heic', 'image/heic', heic)]
  for (const index of pictures.keys()) call('record.add', { tableId: table.id, values: { title: `Cover ${index + 1}` } })
  doc.markSaved()
  const bytes = Buffer.from(doc.save()).toString('base64')
  doc.free()
  return { bytes, tableId: table.id, field: (files.field ?? files).name, pictures }
}
const COVERS = coversFixture()
const LARGE = fixture('Messages.ktable', 1137)

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
// The date steps expect local time eight hours ahead of UTC, as the gate did.
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, timezoneId: 'Asia/Shanghai' })
// WebKit knows no clipboard-write permission: writing needs only the key press's user gesture.
await context.grantPermissions(which === 'webkit' ? ['clipboard-read'] : ['clipboard-read', 'clipboard-write'], { origin })
// In every frame (the editor's iframe too): every `execute` the engine worker is sent, with its
// answer; and every text the canvas draws.
await context.addInitScript(() => {
  const calls = []
  window.__engineCalls = calls
  // How many records each axis the editor's arrangement answered shows (gridOpen, gridSync).
  const arranged = []
  window.__arranged = arranged
  const Base = window.Worker
  if (Base) {
    window.Worker = class extends Base {
      constructor(...args) {
        super(...args)
        const pending = new Map()
        this.__pending = pending
        this.addEventListener('message', (event) => {
          const data = event.data
          const call = data && pending.get(data.id)
          if (!call) return
          pending.delete(data.id)
          if (call.invoke) {
            // An arrangement's axis (format v2): how many records it shows is at byte 16.
            const value = data.value
            const bytes = value instanceof ArrayBuffer ? new Uint8Array(value) : ArrayBuffer.isView(value) ? new Uint8Array(value.buffer, value.byteOffset, value.byteLength) : null
            if (bytes && bytes.byteLength >= 32) arranged.push(new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(16, true))
            return
          }
          call.ok = data.ok === true
          if (call.ok) {
            try {
              const answer = JSON.parse(data.value?.result ?? 'null')
              call.result = answer?.result
              call.change = answer?.change ?? null
            } catch {
              call.result = data.value?.result
            }
          } else call.error = data.error
        })
      }
      postMessage(message, ...rest) {
        const request = message && message.request
        if (request && request.method === 'execute') {
          const call = { command: request.command, params: JSON.parse(JSON.stringify(request.params ?? {})) }
          calls.push(call)
          this.__pending.set(message.id, call)
        } else if (request && request.method === 'invoke' && (request.name === 'gridOpen' || request.name === 'gridSync')) {
          this.__pending.set(message.id, { invoke: request.name })
        }
        return super.postMessage(message, ...rest)
      }
    }
  }
  // The clipboard events each frame saw, after the editor's handlers (for the copy step's report).
  const clipboardEvents = []
  window.__clipboardEvents = clipboardEvents
  for (const type of ['beforecopy', 'copy', 'paste']) {
    window.addEventListener(type, (event) => {
      if (clipboardEvents.length > 50) clipboardEvents.splice(0, 25)
      clipboardEvents.push(`${type}${event.defaultPrevented ? ' handled' : ''}${event.clipboardData ? ` [${[...event.clipboardData.types].join(', ')}]` : ''}`)
    })
  }
  const draws = []
  window.__textDraws = draws
  const fillText = CanvasRenderingContext2D.prototype.fillText
  CanvasRenderingContext2D.prototype.fillText = function (text, x, y, maxWidth) {
    if (draws.length > 20000) draws.splice(0, 10000)
    draws.push({ text: String(text), textAlign: this.textAlign, y })
    return maxWidth === undefined ? fillText.call(this, text, x, y) : fillText.call(this, text, x, y, maxWidth)
  }
})
const page = await context.newPage()
const errors = []
let failures = 0
// The test running when a page error came, so a late report still names its step.
let running = 'opening the development host'
page.on('pageerror', (error) => errors.push(`${running}: ${error.message}`))
// Console errors (all frames) are not failures; a failed step shows the ones it saw.
const consoleErrors = []
page.on('console', (message) => {
  if (message.type() === 'error') consoleErrors.push(message.text())
})
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
/** Runs one test: an exception fails it and the next one still runs. */
async function test(name, body) {
  if (process.env.FLOW_ONLY && !new RegExp(process.env.FLOW_ONLY).test(name)) return
  running = name
  try {
    await body()
  } catch (error) {
    if (process.env.FLOW_SHOTS) await page.screenshot({ path: `${process.env.FLOW_SHOTS}/${name.replace(/\W+/g, '-')}.png` }).catch(() => {})
    step(name, false, error instanceof Error ? error.message.split('\n').slice(0, 3).join(' ') : String(error))
  }
}

const kit = page.frameLocator('#kit')
const frame = () => page.frames().find((candidate) => candidate !== page.mainFrame() && candidate.url().includes('index.html'))
const editor = () => kit.getByTestId('ktable-editor')
const stage = () => kit.locator('.data-inline-grid-canvas [data-ktable-grid-stage="true"]')
/** The grid's text editor: the focused textarea on the active cell, shown while a cell is edited. */
const cellEditor = () => kit.locator('.data-inline-grid-canvas textarea[data-ktable-grid-input]')
/** Waits for the cell editor to show (the textarea is on the grid, invisible, until a cell is edited). */
const editorShown = () => until(() => cellEditor().evaluate((element) => element.style.pointerEvents === 'auto'))
/**
 * Waits for the cell editor to hold `text`, the cell's value, which it reads from the engine after
 * it shows: a person sees the value before typing over it (what is typed before it arrives goes
 * after it, regressions/issue-cell-editor-early-typing, so a fill made then would not replace it).
 */
const editorHolds = (text) => until(async () => (await cellEditor().inputValue()) === text)
/** The engine commands the editor's worker was sent since `from` (a count from `mark()`), with their answers. */
const mark = async () => frame().evaluate(() => window.__engineCalls.length)
const sent = async (from, command) => (await frame().evaluate((from) => window.__engineCalls.slice(from), from)).filter((call) => call.ok !== undefined && (!command || call.command === command))
const writes = async (from) => (await sent(from)).filter((call) => /^(edit\.transact|history\.(undo|redo)|record\.(add|set|delete|bulk\w*)|field\.\w+|tableView\.(set|setField|add)|table\.\w+)$/.test(call.command) && !/linkCandidates|listFields/.test(call.command))
/** Runs engine commands from the host (`ai/run`) as `options` say: the host's own (`origin: 'system'`), in the editor's form, or else the agent's, in the form an agent is offered. */
const run = (steps, options = {}) => page.evaluate(async ({ steps, options }) => window.devHost.connection().ai.run(steps, false, options), { steps, options })
const engine = async (method, params = {}) => {
  const answer = await run([{ command: method, params }], { origin: 'system' })
  const result = answer.completed[0].result
  return (typeof result === 'string' ? JSON.parse(result) : result).result
}
const tables = async () => (await engine('file.get')).tables
const records = async (tableId) => (await engine('record.list', { tableId })).items
const drew = (predicate) => frame().evaluate((source) => window.__textDraws.some(new Function('draw', `return (${source})(draw)`)), predicate.toString())
/**
 * The platform's command key, as the kit editor reads the platform (`isMac()`: navigator.platform).
 * Not the user agent: Playwright's WebKit names a Mac in it on every system, and on Linux (CI sets
 * PLAYWRIGHT_NO_UA_PLATFORM) the browser and the editor take Ctrl, so Meta+C copied nothing there.
 */
const modifier = () => frame().evaluate(() => (/Mac|iPhone|iPad/i.test(navigator.platform) ? 'Meta' : 'Control'))

/** Chooses a row of the frame's menu `menu` (Edit, Insert, View, File): the row with `uiId` (`control:new-record`, `command:edit.undo`), through the submenu `submenu` when given. */
async function menuRow(menu, uiId, submenu) {
  await kit.getByTestId(`table-menu-${menu}`).click()
  if (submenu) await kit.locator(`[data-kit-ui-id="menu:${menu}/${submenu}"]`).first().hover()
  const row = kit.locator(`.kui-popover [data-kit-ui-id="${uiId}"]`).first()
  await row.waitFor({ timeout: 5000 })
  await row.click()
}

/** Opens `bytes` (base64) in the development host, at `view` when given, and waits for the table editor and its records. */
async function open(name, bytes, view) {
  await page.evaluate(async ({ name, bytes, view }) => {
    const binary = atob(bytes)
    const data = new Uint8Array(binary.length)
    for (let index = 0; index < binary.length; index += 1) data[index] = binary.charCodeAt(index)
    await window.devHost.open(name, data.buffer, view ? { view } : {})
  }, { name, bytes, view })
  await page.waitForFunction((name) => document.getElementById('status')?.textContent?.startsWith(`${name} open in `), name, { timeout: 60000 })
  await editor().waitFor({ timeout: 30000 })
  await kit.locator('.data-inline-footer').filter({ hasText: /\d+ records/ }).waitFor({ timeout: 30000 })
  // The grid draws its first frame.
  await until(() => drew((draw) => draw.text === 'Phase 2 wrap'))
}

try {
  await page.goto(`${origin}/dev.html?locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  // The sample's grid draws its first frame, which waits for Inter, before the first test opens
  // another file, as a person sees the page before choosing one: opening a file loads the editor's
  // frame again, and WebKit reports the fetch of Inter it stops then as a page error ("cannot load
  // .../resources/fonts/<sha256>.ttf due to access control checks").
  await until(() => drew((draw) => draw.text === 'Write the brief'), 600)

  // 1. Opens the file and mounts the editor's shell.
  await test('opens the table and mounts the editor', async () => {
    await open('Tasks.ktable', SMALL)
    const counts = await Promise.all([
      kit.locator('.data-inline-title-block').count(),
      kit.locator('.data-inline-topbar .data-inline-icon-button').count(),
      kit.getByRole('button', { name: 'Grid view' }).count(),
      kit.getByRole('button', { name: 'All tasks' }).count(),
      kit.getByTestId('ktable-view-switcher').count(),
    ])
    step('opens the table and mounts the editor', counts.join() === '0,0,1,0,1', counts.join())
  })

  // 3. Every grid toolbar control has its marker.
  await test('marks every grid toolbar control', async () => {
    const markers = ['filter', 'sort', 'group', 'row-height', 'freeze', 'search']
    const visible = await Promise.all(markers.map((marker) => kit.getByTestId(`ktable-toolbar-${marker}`).isVisible()))
    step('marks every grid toolbar control', visible.every(Boolean), markers.filter((_, index) => !visible[index]).join())
  })

  // 4. Filter opens its menu and closes on a second click.
  await test('Filter opens and closes on a second click', async () => {
    const before = await kit.getByTestId('ktable-toolbar-filter-menu').count()
    await kit.getByTestId('ktable-toolbar-filter').click()
    const opened = await until(() => kit.getByTestId('ktable-toolbar-filter-menu').isVisible())
    await kit.getByTestId('ktable-toolbar-filter').click()
    const closed = await until(async () => (await kit.getByTestId('ktable-toolbar-filter-menu').count()) === 0)
    step('Filter opens and closes on a second click', before === 0 && opened && closed)
  })

  // 5. Sort and Group open their menus; Escape closes.
  await test('Sort and Group open their menus', async () => {
    await kit.getByTestId('ktable-toolbar-sort').click()
    const sort = await until(() => kit.getByTestId('ktable-toolbar-sort-menu').isVisible())
    await page.keyboard.press('Escape')
    const closed = await until(async () => (await kit.getByTestId('ktable-toolbar-sort-menu').count()) === 0)
    await kit.getByTestId('ktable-toolbar-group').click()
    const group = await until(() => kit.getByTestId('ktable-toolbar-group-menu').isVisible())
    await page.keyboard.press('Escape')
    await until(async () => (await kit.getByTestId('ktable-toolbar-group-menu').count()) === 0)
    step('Sort and Group open their menus, Escape closes', sort && closed && group)
  })

  // 6. A sort rule's controls stay inside the popover.
  await test('keeps the sort rule inside the popover', async () => {
    await kit.getByTestId('ktable-toolbar-sort').click()
    const menu = kit.getByTestId('ktable-toolbar-sort-menu')
    await menu.getByRole('button', { name: 'Add another sort' }).click()
    const row = menu.locator('.data-inline-sort-row').first()
    const field = row.locator('.data-inline-sort-field')
    const direction = row.locator('.data-inline-sort-direction')
    const remove = row.getByRole('button', { name: 'Remove sort' })
    // The rule's field is a Tessera MenuSelect (the field's icon on each choice): its menu draws at
    // the end of the page, each row with the test id `${testId}-${field name}`.
    await field.click()
    await kit.getByTestId('ktable-sort-field-0-received_at').click()
    await direction.locator('select[aria-label="Sort direction"]').selectOption('descending')
    // The view keeps its sort (the editor saves a view's settings half a second after a change),
    // as a person sees the rows sorted before removing the rule again. Removed while that save is
    // under way, the rule came back with the save's answer, and the next steps found the rows
    // sorted (seen in WebKit on a hosted runner).
    const savedSorts = async () => (await tables())[0].views[0].config?.sorts?.length ?? 0
    await until(async () => (await savedSorts()) === 1, 100)
    const label = await direction.locator('select[aria-label="Sort direction"]').evaluate((select) => select.selectedOptions[0]?.text ?? '')
    const [menuBox, rowBox, fieldBox, directionBox, removeBox] = await Promise.all([menu, row, field, direction, remove].map((part) => part.boundingBox()))
    const inside = rowBox.x >= menuBox.x && removeBox.x + removeBox.width <= menuBox.x + menuBox.width && fieldBox.width > 80 && directionBox.width > 120
    step('keeps the sort rule inside the popover', inside && label === 'Latest → Earliest', JSON.stringify({ label, menuBox, rowBox, removeBox, field: fieldBox.width, direction: directionBox.width }))
    await remove.click()
    await page.keyboard.press('Escape')
    await until(async () => (await savedSorts()) === 0, 100)
  })

  // 7. Search takes typing.
  await test('search takes typing', async () => {
    const search = kit.getByTestId('ktable-toolbar-search')
    const empty = (await search.inputValue()) === ''
    await search.fill('phase 2')
    step('search takes typing', empty && (await search.inputValue()) === 'phase 2')
    await search.fill('')
  })

  // 7b. The engine arranges the view (kition-table-arrange): the search keeps the records that hold
  // it, any field, case ignored, and clearing it shows them all again.
  await test('the search keeps the records that hold it', async () => {
    const search = kit.getByTestId('ktable-toolbar-search')
    // The footer's first part is the count; the edit hint follows it with no space between in textContent.
    const footer = kit.locator('.data-inline-footer > span').first()
    // "1 record", "2 records" (the footer's plural, regressions/issue-footer-count-plural).
    const shows = (count) => until(async () => new RegExp(`(^|\\D)${count} ${count === 1 ? 'record\\b' : 'records'}`).test(await footer.textContent()))
    await search.fill('PHASE')
    const both = await shows(2)
    await search.fill('deferred')
    const one = await shows(1)
    await search.fill('nothing like it')
    const none = await shows(0)
    await search.fill('')
    const all = await shows(2)
    step('the search keeps the records that hold it', both && one && none && all, JSON.stringify({ both, one, none, all }))
  })

  // 11. Editing a text cell shows one brand-purple border.
  await test('a text cell editor has one brand border', async () => {
    await stage().click({ position: { x: 145, y: 48 } })
    await stage().dblclick({ position: { x: 145, y: 48 } })
    const input = cellEditor()
    await editorShown()
    const focused = await input.evaluate((element) => element === document.activeElement)
    const style = await input.evaluate((element) => {
      const computed = getComputedStyle(element)
      return { borderColor: computed.borderColor, boxShadow: computed.boxShadow }
    })
    step('a text cell editor has one brand border', focused && style.borderColor === 'rgb(12, 131, 117)' && style.boxShadow === 'none', JSON.stringify(style))
    await page.keyboard.press('Escape')
  })

  // 12. Content is centred, dates are formatted, and Copy goes to the system clipboard.
  await test('copies the selected cell to the system clipboard', async () => {
    // The first row's middle is at 52 (a 32 px header, 40 px rows); the engine puts the text's
    // alphabetic baseline below it by half of Inter's ascent less its descent (the face the grid
    // draws with), as a browser centres a line box.
    const below = await frame().evaluate(() => {
      const metrics = Object.assign(document.createElement('canvas').getContext('2d'), { font: '13px KitionTableSans' }).measureText('x')
      return (metrics.fontBoundingBoxAscent - metrics.fontBoundingBoxDescent) / 2
    })
    const centred = await until(() => frame().evaluate((baseline) => window.__textDraws.some((draw) => draw.text === 'Phase 2 wrap' && draw.textAlign === 'center' && Math.abs(draw.y - baseline) < 0.75), 52 + below))
    step('draws grid content centred', centred, JSON.stringify({ baseline: 52 + below, drawn: await frame().evaluate(() => window.__textDraws.filter((draw) => draw.text === 'Phase 2 wrap').slice(-2)) }))
    const dates = await frame().evaluate(() => {
      const raw = '2026-07-23T04:14:47Z'
      const date = new Date(raw)
      const pad = (value) => String(value).padStart(2, '0')
      const expected = `${date.getFullYear()}/${pad(date.getMonth() + 1)}/${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
      return { formatted: window.__textDraws.some((draw) => draw.text === expected), raw: window.__textDraws.some((draw) => draw.text === raw), expected }
    })
    step('draws dates formatted, not raw', dates.formatted && !dates.raw && dates.expected === '2026/07/23 12:14', JSON.stringify(dates))
    await stage().hover({ position: { x: 145, y: 48 } })
    await stage().click({ position: { x: 145, y: 48 } })
    const seen = consoleErrors.length
    // Which clipboard the frame offers: the grid's copy key writes through navigator.clipboard
    // (regressions/issue-grid-copy-keys).
    const api = await frame().evaluate(() => ({ write: typeof navigator.clipboard?.write, item: typeof ClipboardItem, focus: document.activeElement?.tagName ?? null }))
    // In WebKit the person copies once the selection has settled (the editor reads a small
    // selection's text 30 ms after it changes, and the copy then writes it at once).
    if (which === 'webkit') await page.waitForTimeout(300)
    await page.keyboard.press(`${await modifier()}+c`)
    let copied = ''
    if (which === 'webkit') {
      // Playwright's WebKit on Linux answers navigator.clipboard.readText() with nothing whatever
      // the clipboard holds: the browser's own paste shows what it holds, as a person pastes it
      // somewhere else (a text box of the host page, outside the editor).
      const key = await modifier()
      await until(async () => {
        await page.evaluate(() => {
          const probe = document.createElement('textarea')
          probe.id = 'clipboard-probe'
          document.body.append(probe)
          probe.focus()
        })
        await page.keyboard.press(`${key}+v`)
        copied = await page.evaluate(() => {
          const probe = document.getElementById('clipboard-probe')
          probe.remove()
          return probe.value
        })
        return copied === 'Phase 2 wrap'
      })
    } else {
      await until(async () => (copied = await page.evaluate(() => navigator.clipboard.readText())) === 'Phase 2 wrap')
    }
    const events = { editor: await frame().evaluate(() => window.__clipboardEvents.slice(-4)), host: await page.evaluate(() => window.__clipboardEvents.slice(-2)) }
    step('copies the selected cell to the system clipboard', copied === 'Phase 2 wrap', JSON.stringify({ copied, api, events, consoleErrors: consoleErrors.slice(seen, seen + 3) }))
  })

  // 14. Undo and Redo keys run the engine's undo and redo.
  await test('Undo and Redo keys run the engine', async () => {
    // A fresh copy of the file: the sort step before saved a sort to the view and removed it
    // again, two writes Undo would take back.
    await open('Tasks.ktable', SMALL)
    const disabled = (await kit.getByTestId('table-undo').isDisabled()) && (await kit.getByTestId('table-redo').isDisabled())
    step('Undo and Redo start disabled', disabled)
    const [table] = await tables()
    const first = (await records(table.id))[0]
    // An edit to undo: type over the first title.
    await stage().click({ position: { x: 145, y: 48 } })
    await stage().dblclick({ position: { x: 145, y: 48 } })
    const input = cellEditor()
    const shown = (await editorShown()) && (await editorHolds(first.values.title))
    await input.fill('Phase 2 renamed')
    const typed = await input.inputValue()
    await page.keyboard.press('Enter')
    await until(async () => (await records(table.id))[0].values.title === 'Phase 2 renamed')
    const titles = (await records(table.id)).map((record) => record.values.title)
    step('types into a cell', titles[0] === 'Phase 2 renamed', JSON.stringify({ shown, typed, titles }))
    await until(() => kit.getByTestId('table-undo').isEnabled())
    await stage().click({ position: { x: 145, y: 88 } })
    const from = await mark()
    const key = await modifier()
    await page.keyboard.press(`${key}+z`)
    await until(async () => (await sent(from, 'history.undo')).length === 1)
    await until(async () => (await records(table.id))[0].values.title === first.values.title)
    const undone = (await records(table.id))[0].values.title
    step('Cmd/Ctrl+Z runs one engine undo', (await sent(from, 'history.undo')).length === 1 && undone === 'Phase 2 wrap', undone)
    await page.keyboard.press(`${key}+Shift+z`)
    await until(async () => (await sent(from, 'history.redo')).length === 1)
    await until(async () => (await records(table.id))[0].values.title === 'Phase 2 renamed')
    const redone = (await records(table.id))[0].values.title
    step('Cmd/Ctrl+Shift+Z runs one engine redo', (await sent(from, 'history.redo')).length === 1 && redone === 'Phase 2 renamed', redone)
  })

  // 13. Date cells open a compact calendar and time menu.
  await test('opens a date cell in a compact calendar', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const first = (await records(table.id))[0]
    await stage().hover({ position: { x: 545, y: 48 } })
    await stage().click({ position: { x: 545, y: 48 } })
    const dateEditor = kit.getByTestId('table-date-cell-editor')
    const calendar = kit.getByTestId('table-date-calendar')
    await calendar.waitFor({ timeout: 5000 })
    const text = await dateEditor.textContent()
    const box = await calendar.boundingBox()
    const native = await kit.locator('input[type="datetime-local"]').count()
    step('opens a date cell in a compact calendar', text.includes('2026-07-23') && text.includes('12:14') && native === 0 && box.width <= 290 && box.height <= 390, JSON.stringify({ text, box }))
    const next = await frame().evaluate(() => {
      const date = new Date('2026-07-23T04:14:47Z')
      date.setDate(date.getDate() + 1)
      const pad = (value) => String(value).padStart(2, '0')
      return { key: `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`, stored: date.toISOString() }
    })
    const from = await mark()
    await calendar.locator(`[data-date="${next.key}"]`).click()
    await until(async () => (await calendar.count()) === 0 || !(await calendar.isVisible()))
    await until(async () => (await writes(from)).length > 0)
    const made = await writes(from)
    const stored = (await records(table.id)).find((record) => record.id === first.id).values.received_at
    const one = made.length === 1 && made[0].command === 'record.set' && made[0].params.values?.received_at === next.stored && made[0].ok
    step('picking a day writes one record.set', one && stored === next.stored, JSON.stringify({ made: made.map((call) => [call.command, call.params.values]), stored }))
    await stage().click({ position: { x: 545, y: 48 } })
    await calendar.waitFor({ timeout: 5000 })
    await dateEditor.getByTestId('table-date-time-trigger').click()
    const menu = kit.getByTestId('table-date-time-menu')
    await menu.waitFor({ timeout: 5000 })
    const menuBox = await menu.boundingBox()
    step('opens a compact time menu', (await menu.textContent()).includes('12:14') && menuBox.width <= 100 && menuBox.height <= 250, JSON.stringify(menuBox))
    await page.keyboard.press('Escape')
    await page.keyboard.press('Escape')
  })

  // 15. A 3x3 paste over two rows and past the end is one engine transact.
  await test('pastes a 3x3 block as one transact', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    await stage().click({ position: { x: 145, y: 48 } })
    const from = await mark()
    const tsv = ['a1\tb1\t2026-01-01', 'a2\tb2\t2026-01-02', 'a3\tb3\t2026-01-03'].join('\n')
    await frame().evaluate((text) => {
      const clipboardData = new DataTransfer()
      clipboardData.setData('text/plain', text)
      window.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }))
    }, tsv)
    await until(async () => (await writes(from)).length > 0)
    await page.waitForTimeout(300)
    const made = await writes(from)
    const ops = made[0]?.params.ops?.map((op) => op.op) ?? []
    step('pastes a 3x3 block as one engine transact', made.length === 1 && made[0].command === 'edit.transact' && made[0].ok && ops.join() === 'cells.set,records.create', JSON.stringify(made.map((call) => [call.command, call.params.ops?.map((op) => op.op), call.error])))
    const titles = (await records(table.id)).map((record) => record.values.title)
    step('the pasted rows are in the table', titles.join() === 'a1,a2,a3', titles.join())
  })

  // 16. Dragging a row onto the first is one records.move.
  await test('drags a row as one records.move', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const [one, two] = await records(table.id)
    const box = await stage().boundingBox()
    const from = await mark()
    await page.mouse.move(box.x + 12, box.y + 92)
    await page.mouse.down()
    await page.mouse.move(box.x + 12, box.y + 52, { steps: 8 })
    await page.mouse.up()
    await until(async () => (await writes(from)).length > 0)
    await page.waitForTimeout(300)
    const made = await writes(from)
    // The host's run reads a record's key as an agent names it (`record:<key>`); the editor's own
    // commands take the bare key.
    const key = (record) => record.rowKey.replace(/^record:/, '')
    const expected = JSON.stringify([{ op: 'records.move', tableId: table.id, rowKeys: [key(two)], before: key(one) }])
    step('drags a row as one engine transact with records.move', made.length === 1 && made[0].command === 'edit.transact' && JSON.stringify(made[0].params.ops) === expected && made[0].ok, JSON.stringify(made.map((call) => [call.command, call.params])))
    const order = (await records(table.id)).map((record) => record.values.title)
    step('the row moved', order.join() === 'Phase 3 deferred,Phase 2 wrap', order.join())
  })

  // 10. Dragging a column header is one fields.move.
  await test('drags a column as one fields.move', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const score = table.fields.find((field) => field.name === 'score')
    const box = await stage().boundingBox()
    const from = await mark()
    await page.mouse.move(box.x + 345, box.y + 16)
    await page.mouse.down()
    await page.mouse.move(box.x + 85, box.y + 16, { steps: 8 })
    await page.mouse.up()
    await until(async () => (await writes(from)).length > 0)
    await page.waitForTimeout(300)
    const made = await writes(from)
    const expected = JSON.stringify([{ op: 'fields.move', tableId: table.id, fieldIds: [score.id], toIndex: 0 }])
    step('drags a column as one engine transact with fields.move', made.length === 1 && made[0].command === 'edit.transact' && JSON.stringify(made[0].params.ops) === expected && made[0].ok, JSON.stringify(made.map((call) => [call.command, call.params])))
    const order = (await tables())[0].fields.map((field) => field.name)
    step('the column moved', order[0] === 'score', order.join())
  })

  // 9. Dragging a header boundary resizes the column and saves its width.
  await test('resizes a column and saves the width', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const title = table.fields.find((field) => field.isPrimary)
    const box = await stage().boundingBox()
    const cursor = () => stage().evaluate(async (node) => {
      await new Promise((resolve) => requestAnimationFrame(() => resolve()))
      return node.style.cursor
    })
    // Three 24px row controls, and every field starts 200px wide.
    const expected = box.x + 72 + 200
    const y = box.y + 16
    let boundary = null
    for (let delta = -12; delta <= 12 && boundary == null; delta += 1) {
      await page.mouse.move(expected + delta, y)
      if ((await cursor()) === 'ew-resize') boundary = expected + delta
    }
    step('finds the column boundary', boundary != null)
    const from = await mark()
    await page.mouse.down()
    await page.mouse.move(boundary + 80, y, { steps: 8 })
    await page.mouse.up()
    await until(async () => (await writes(from)).length > 0)
    await page.waitForTimeout(300)
    const made = await writes(from)
    // The width is saved once, on release.
    const saved = made.length >= 1 && made.every((call) => call.command === 'tableView.setField' && call.params.fieldId === title.id && call.ok) && made.at(-1).params.width === 280
    step('saves the width with tableView.setField', saved, JSON.stringify(made.map((call) => [call.command, call.params])))
    await page.mouse.move(boundary + 80, y)
    step('the new boundary resizes', await until(async () => (await cursor()) === 'ew-resize'))
  })

  // 8. The horizontal scrollbar lines up with the grid.
  await test('aligns the horizontal scrollbar with the grid', async () => {
    await page.setViewportSize({ width: 720, height: 720 })
    await open('Tasks.ktable', SMALL)
    const canvas = kit.locator('.data-inline-grid-canvas')
    // The grid's scroll container is the stage: its scroll bars are the grid's own.
    const scroller = canvas.locator('[data-ktable-grid-stage="true"]')
    await scroller.waitFor({ timeout: 5000 })
    const [canvasBox, scrollerBox] = await Promise.all([canvas.boundingBox(), scroller.boundingBox()])
    const range = await scroller.evaluate((element) => ({ maximum: element.scrollWidth - element.clientWidth, scrollLeft: element.scrollLeft }))
    const aligned = Math.abs(scrollerBox.x - canvasBox.x) <= 1 && Math.abs(scrollerBox.width - canvasBox.width) <= 1
    step('aligns the horizontal scrollbar with the grid', aligned && range.maximum > 0 && range.scrollLeft === 0, JSON.stringify({ canvasBox, scrollerBox, range }))
    await page.setViewportSize({ width: 1440, height: 900 })
  })

  // 8b. At 768 px (the kit's width in a 1024 px Kition window, beside its sidebar) the row of the
  // views and the tools keeps "Search records" in view, and there is one Undo and one Redo: the
  // frame's (HistoryButtons), first in the toolbar's row, none in the top bar.
  await test('keeps search in view at 768 and shows one Undo and Redo', async () => {
    await page.setViewportSize({ width: 768, height: 768 })
    await open('Tasks.ktable', SMALL)
    const search = kit.getByTestId('ktable-toolbar-search')
    await search.waitFor({ timeout: 5000 })
    // Beside the sidebar of tables the row is narrow enough for the search to show as its icon (the
    // toolbar's last step); in the person's use it is as wide as before, and stays in view.
    const box = await search.boundingBox()
    const inView = box !== null && box.x >= 0 && box.x + box.width <= 768
    await search.click()
    await page.waitForTimeout(300)
    const focused = await search.boundingBox()
    const usable = focused !== null && focused.x >= 0 && focused.x + focused.width <= 768 && focused.width >= 60
    await search.blur()
    step('search records stays in view at 768 px', inView && usable, JSON.stringify({ box, focused }))
    const undo = { frame: await kit.getByTestId('table-undo').count(), bar: await kit.getByTestId('ktable-toolbar-undo').count() }
    const redo = { frame: await kit.getByTestId('table-redo').count(), bar: await kit.getByTestId('ktable-toolbar-redo').count() }
    const placed = await kit.getByTestId('ktable-view-bar').evaluate((row) => {
      const doc = row.ownerDocument
      const undo = doc.querySelector('[data-testid="table-undo"]')
      const redo = doc.querySelector('[data-testid="table-redo"]')
      const top = doc.querySelector('[data-testid="table-top-bar"]')
      // Undo and Redo come first in the row: nothing of the row's before them.
      const first = row.firstElementChild?.contains(undo) ?? false
      return { inRow: Boolean(undo && redo && row.contains(undo) && row.contains(redo)), first, inTopBar: Boolean(top && (top.contains(undo) || top.contains(redo))) }
    })
    step('one Undo and one Redo, the frame\'s, first in the toolbar', undo.frame === 1 && undo.bar === 0 && redo.frame === 1 && redo.bar === 0 && placed.inRow && placed.first && !placed.inTopBar, JSON.stringify({ undo, redo, placed }))
    await page.setViewportSize({ width: 1440, height: 900 })
  })

  // 8c. The views and the view's tools share one row, no taller than a toolbar (44 px), with the
  // grid right under it, left-aligned: the view's drop-down, then the tools right after it (they do
  // not drift right in a wide window), and only the search at the far right. At 480 px the tools
  // scroll in their strip, and each one is still reached and opens its panel; the search shows as
  // its icon there (the toolbar's last step) and, used, is as wide as before and in view.
  await test('the views and the tools share one row', async () => {
    await open('Tasks.ktable', SMALL)
    const layout = () =>
      kit.getByTestId('ktable-view-bar').evaluate((row) => {
        const doc = row.ownerDocument
        const box = (element) => element?.getBoundingClientRect() ?? null
        const bar = box(row)
        const parts = {
          views: doc.querySelector('[data-testid="ktable-view-tabs"]'),
          switcher: doc.querySelector('[data-testid="ktable-view-switcher"]'),
          tools: doc.querySelector('.data-inline-property-bar'),
          addRecord: doc.querySelector('.data-inline-add-record-button'),
          filter: doc.querySelector('[data-testid="ktable-toolbar-filter"]'),
          search: doc.querySelector('[data-testid="ktable-toolbar-search"]'),
        }
        // Every part is in the row and inside its box (its top and bottom within the row's).
        const inRow = Object.entries(parts)
          .filter(([, element]) => {
            const seen = box(element)
            return !(element && row.contains(element) && seen.height > 0 && seen.top >= bar.top - 0.5 && seen.bottom <= bar.bottom + 0.5)
          })
          .map(([name]) => name)
        const views = box(parts.views)
        const tools = box(parts.tools)
        const search = box(parts.search)
        const grid = box(doc.querySelector('.data-inline-grid-canvas'))
        const strip = doc.querySelector('.data-inline-property-tools')
        return {
          height: bar.height,
          rows: doc.querySelectorAll('.data-inline-topbar').length,
          outside: inRow,
          // One row: the views' part and the tools' part have the same middle.
          sameMiddle: views && tools ? Math.abs(views.top + views.height / 2 - (tools.top + tools.height / 2)) <= 1 : false,
          viewsFirst: views && tools ? tools.left >= views.right - 0.5 : false,
          viewsWidth: views ? Math.round(views.width) : 0,
          // Left-aligned: the tools start right after the views (a separator and its gaps between).
          toolsAfterViews: views && tools ? Math.round(tools.left - views.right) : null,
          // The search alone at the row's right end.
          searchAtEnd: search ? Math.round(bar.right - search.right) : null,
          searchInView: search ? search.left >= 0 && search.right <= doc.documentElement.clientWidth : false,
          searchWidth: search ? Math.round(search.width) : 0,
          // The toolbar's last step (useToolbarFit): the search shows as its icon until it is used.
          compact: row.dataset.compact ?? null,
          gridUnder: grid ? Math.round(grid.top - bar.bottom) : null,
          scrolls: strip ? strip.scrollWidth > strip.clientWidth + 1 : null,
        }
      })
    const placed = (seen) => seen.height <= 44.5 && seen.rows === 1 && seen.outside.length === 0 && seen.sameMiddle && seen.viewsFirst && seen.viewsWidth >= 100 && seen.searchInView && (seen.searchWidth >= 60 || seen.compact === '3') && seen.gridUnder === 0
    const wide = await layout()
    step('one row holds the views and the tools, a toolbar high, the grid right under it', placed(wide) && wide.searchWidth >= 60 && wide.scrolls === false, JSON.stringify(wide))
    step('the tools start right after the views and the search ends the row', wide.toolsAfterViews !== null && wide.toolsAfterViews <= 24 && wide.searchAtEnd !== null && wide.searchAtEnd <= 16, JSON.stringify(wide))
    const size = page.viewportSize()
    // A failed step still gives the next tests their window (the sidebar starts hidden under 720 px).
    try {
      await page.setViewportSize({ width: 480, height: size.height })
      await page.waitForTimeout(300)
      const narrow = await layout()
      const reached = []
      for (const marker of ['filter', 'sort', 'group', 'row-height', 'freeze']) {
        await kit.getByTestId(`ktable-toolbar-${marker}`).click({ timeout: 5000 })
        const opened = await until(() => kit.getByTestId(`ktable-toolbar-${marker}-menu`).isVisible())
        await page.keyboard.press('Escape')
        const closed = await until(async () => (await kit.getByTestId(`ktable-toolbar-${marker}-menu`).count()) === 0)
        if (!(opened && closed)) reached.push(marker)
      }
      // The search, used, is as wide as before and stays in the row and in view.
      await kit.getByTestId('ktable-toolbar-search').click()
      await page.waitForTimeout(300)
      const searching = await layout()
      await kit.getByTestId('ktable-toolbar-search').blur()
      step('at 480 px the row stays one row and every tool is reached and opens', placed(narrow) && narrow.scrolls === true && reached.length === 0 && placed(searching) && searching.searchWidth >= 60, JSON.stringify({ narrow, searching, notReached: reached }))
    } finally {
      await page.setViewportSize(size)
    }
  })

  // 2. The grid reads no records: the engine arranges every record of the table (the axis holds
  // all 1,137) and the grid draws them from its bands; the footer counts them, and a sort keeps
  // every one.
  await test('arranges the whole table without reading it', async () => {
    await open('Messages.ktable', LARGE)
    const reads = (await sent(0, 'record.list')).filter((call) => call.ok)
    const footer = kit.locator('.data-inline-footer')
    const shown = async () => (await frame().evaluate(() => window.__arranged)).at(-1)
    step('arranges the whole table without reading it', reads.length === 0 && (await shown()) === 1137 && (await footer.textContent()).includes('1137 records'), JSON.stringify({ reads: reads.map((call) => call.params), axis: await shown() }))
    await kit.getByTestId('ktable-toolbar-sort').click()
    await kit.getByTestId('ktable-toolbar-sort-menu').getByRole('button', { name: 'Add another sort' }).click()
    // The sort button names its sorts (its label and tooltip) and shows their count in its badge.
    const sortButton = kit.getByTestId('ktable-toolbar-sort')
    await until(async () => (await sortButton.getAttribute('aria-label')) === 'Sort (1)')
    const label = `${await sortButton.getAttribute('aria-label')} [${(await sortButton.locator('.data-inline-toolbar-badge').textContent().catch(() => '')) ?? ''}]`
    await page.keyboard.press('Escape')
    await page.waitForTimeout(300)
    const sorted = await shown()
    step('a sort keeps every record', label === 'Sort (1) [1]' && sorted === 1137 && (await footer.textContent()).includes('1137 records') && (await sent(0, 'record.list')).length === 0, `${label} / ${await footer.textContent()} / ${sorted}`)
  })

  // Changes made through the engine from outside the editor (the agent, a host feature) show live.
  await test('shows changes made outside the editor', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    let reloaded = false
    const editorFrame = frame()
    page.on('framenavigated', (navigated) => {
      if (navigated === editorFrame) reloaded = true
    })
    const [read] = (await page.evaluate(() => window.devHost.connection().ai.inspect())).details.tables
    const key = (await records(table.id))[0].rowKey.replace(/^record:/, '')
    await run([{ command: 'record.set', params: { records: [{ id: `record:${key}`, values: { [read.fields.find((field) => field.name === 'title').id]: 'Changed remotely' } }] } }])
    const agent = await until(async () => (await drew((draw) => draw.text === 'Changed remotely')) && (await kit.locator('.data-inline-footer').textContent()).includes('2 records'))
    step('an agent edit appears in the open grid', agent && !reloaded)
    // The person's own edit, then a workflow's record (a system origin).
    await stage().click({ position: { x: 145, y: 88 } })
    await stage().dblclick({ position: { x: 145, y: 88 } })
    const input = cellEditor()
    const second = (await records(table.id))[1].values.title
    await editorShown()
    await editorHolds(second)
    await input.fill('Mine')
    await page.keyboard.press('Enter')
    await until(async () => (await records(table.id)).some((record) => record.values.title === 'Mine'))
    const answer = await engine('record.add', { tableId: table.id, values: { title: 'From a workflow' }, asOrigin: 'system:workflow' })
    const workflow = await until(async () => (await drew((draw) => draw.text === 'From a workflow')) && (await kit.locator('.data-inline-footer').textContent()).includes('3 records'))
    step('a workflow-created record appears live in the open table', workflow && !reloaded && answer?.id != null)
    const since = await engine('change.list', { version: '' })
    step('the engine reports the workflow write as system:workflow', since.created.some((change) => change.recordId === answer.id && change.origin === 'system:workflow'), JSON.stringify(since.created))
    // The person's Undo reverts their own edit, never the workflow's record.
    await stage().click({ position: { x: 145, y: 48 } })
    const from = await mark()
    await page.keyboard.press(`${await modifier()}+z`)
    await until(async () => (await sent(from, 'history.undo')).length === 1)
    await until(async () => !(await records(table.id)).some((record) => record.values.title === 'Mine'))
    const titles = (await records(table.id)).map((record) => record.values.title)
    step("the person's Undo does not undo the workflow's write", titles.includes('From a workflow') && !titles.includes('Mine') && titles.includes('Phase 3 deferred'), titles.join())
  })

  // New table in the sidebar of tables and dashboards adds a blank table and shows it.
  await test('adds a blank table', async () => {
    const before = await tables()
    await kit.getByTestId('table-add').click()
    await until(async () => (await tables()).length > before.length, 100)
    const after = await tables()
    const added = after.find((table) => !before.some((old) => old.id === table.id))
    const tab = added ? kit.getByTestId(`table-tab-${added.id}`) : null
    if (tab) await until(async () => (await tab.getAttribute('aria-current')) === 'page')
    const current = tab ? await tab.getAttribute('aria-current') : null
    step('adds a blank table and shows it', Boolean(added) && current === 'page', JSON.stringify(after.map((table) => table.title)))
  })

  // Importing a CSV file as a new table through the import dialog.
  await test('imports a CSV file as a new table', async () => {
    const before = await tables()
    const from = await mark()
    await kit.getByTestId('table-import-input').setInputFiles({ name: 'People.csv', mimeType: 'text/csv', buffer: Buffer.from('Name,Points\nAda,10\nGrace,12\n') })
    const title = kit.getByTestId('table-import-new-title')
    await title.waitFor({ timeout: 10000 })
    await title.fill('People')
    await kit.getByRole('button', { name: 'Import', exact: true }).click()
    await until(async () => (await tables()).length > before.length, 100)
    const added = (await tables()).find((table) => !before.some((old) => old.id === table.id))
    const rows = added ? (await records(added.id)).map((record) => Object.values(record.values).join(':')) : []
    const commands = (await sent(from)).map((call) => call.command).filter((command) => /^file\.(previewImport|runImport)$/.test(command))
    step('imports a CSV file as a new table', added?.title === 'People' && rows.length === 2 && rows.join().includes('Ada') && commands.join() === 'file.previewImport,file.runImport', JSON.stringify({ title: added?.title, rows, commands }))
    const current = added ? await kit.getByTestId(`table-tab-${added.id}`).getAttribute('aria-current') : null
    step('shows the imported table', current === 'page')
    // One Undo takes the whole import back and one Redo brings it again.
    await until(() => kit.getByTestId('table-undo').isEnabled())
    await kit.getByTestId('table-undo').click()
    const undone = await until(async () => (await tables()).length === before.length && (await kit.getByTestId(`table-tab-${added?.id}`).count()) === 0)
    await until(() => kit.getByTestId('table-redo').isEnabled())
    await kit.getByTestId('table-redo').click()
    const tab = kit.getByTestId(`table-tab-${added?.id}`)
    const back = await until(async () => (await tab.count()) === 1 && (await records(added?.id)).length === 2)
    step('one Undo takes the imported table back and one Redo brings it again', undone && back, JSON.stringify({ undone, back, titles: (await tables()).map((table) => table.title) }))
    await tab.click()
    await until(async () => (await tab.getAttribute('aria-current')) === 'page')
  })

  // Files dragged from the computer onto the table (the People table just imported): over a cell
  // that holds no files the table says a spreadsheet imports; a spreadsheet dropped opens the import
  // dialog, and an office lock file or a picture is refused with the reason and what to do instead.
  await test('says what a file dropped on the table does', async () => {
    const drop = (name, content = 'x') => frame().evaluate(async ({ name, content }) => {
      const target = document.querySelector('.data-inline-grid-canvas [data-ktable-grid-stage="true"]')
      const box = target.getBoundingClientRect()
      const at = { clientX: box.left + 145, clientY: box.top + 48 }
      const data = new DataTransfer()
      data.items.add(new File([content], name))
      const over = new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: data, ...at })
      target.dispatchEvent(over)
      await new Promise((resolve) => setTimeout(resolve, 100))
      const hint = document.querySelector('[data-testid="table-file-drop"]')?.textContent ?? ''
      target.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: data, ...at }))
      await new Promise((resolve) => setTimeout(resolve, 100))
      return { hint, taken: over.defaultPrevented, after: document.querySelector('[data-testid="table-file-drop"]') != null }
    }, { name, content })
    const said = async (text) => until(async () => (await kit.locator('body').innerText()).includes(text))

    const picture = await drop('photo.png')
    const refused = await said('“Name” is not an attachment field, so “photo.png” cannot go in it.')
    step(
      'a file over a cell that holds none says a spreadsheet imports, and a picture dropped there is refused with why',
      picture.taken && picture.hint.includes('import it into “People”') && !picture.after && refused,
      JSON.stringify(picture),
    )
    await drop('.~budget.xlsx')
    step('an office lock file dropped is named as one', await said('“.~budget.xlsx” is the lock file an office app keeps while a workbook is open'))
    const from = await mark()
    await drop('More people.csv', 'Name,Points\nLin,8\n')
    const dialog = kit.getByTestId('table-import-dialog')
    const opened = await until(async () => ((await dialog.textContent()) ?? '').includes('More people.csv'))
    const previewed = await until(async () => (await sent(from, 'file.previewImport')).length === 1)
    const seen = {
      opened,
      previewed,
      dialogs: await kit.locator('[role="dialog"]').count(),
      body: await kit.locator('[data-testid="table-import-dialog"] .kui-modal-body').evaluate((element) => element.getBoundingClientRect().height).catch(() => null),
      text: (await kit.locator('body').innerText()).slice(-300),
    }
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click().catch(() => undefined)
    await until(async () => (await dialog.count()) === 0)
    step('a spreadsheet dropped on the table opens the import dialog for it', opened && previewed && (await sent(from, 'file.runImport')).length === 0, JSON.stringify(seen))
  })

  // A table from files: one record a file, the file attached, in a new table the bar then shows.
  // This host runs no models, so the table has the plain design and its AI fields stay empty.
  await test('makes a table from files', async () => {
    const before = await tables()
    // File ▸ New Table from Files…
    await menuRow('File', 'control:from-files')
    await kit.getByTestId('table-from-files-dialog').waitFor({ timeout: 10000 })
    const start = kit.getByTestId('table-from-files-start')
    const idle = await start.isDisabled()
    await kit.getByTestId('table-from-files-input').setInputFiles([
      { name: 'cafe.png', mimeType: 'image/png', buffer: Buffer.from('a receipt') },
      { name: 'books.pdf', mimeType: 'application/pdf', buffer: Buffer.from('another receipt') },
    ])
    await kit.getByTestId('table-from-files-request').fill('Archive my receipts')
    await start.click()
    await until(async () => (await tables()).length > before.length, 100)
    await until(async () => (await kit.getByTestId('table-from-files-dialog').count()) === 0, 100)
    const added = (await tables()).find((table) => !before.some((old) => old.id === table.id))
    const rows = added ? await records(added.id) : []
    const names = rows.map((record) => record.values.file_name)
    const attached = rows.map((record) => (record.values.attachment ?? []).map((item) => item.name).join())
    // The files are assets the host keeps: the cells name them by hash.
    const kept = rows.every((record) => (record.values.attachment ?? []).every((item) => /^kition-asset:[0-9a-f]{64}$/.test(item.url)))
    step(
      'makes a table from files, one record a file with the file attached',
      idle && added?.title === 'Files' && names.join() === 'cafe.png,books.pdf' && attached.join() === 'cafe.png,books.pdf' && kept,
      JSON.stringify({ idle, title: added?.title, names, attached, urls: rows.map((record) => (record.values.attachment ?? []).map((item) => item.url)) }),
    )
    const current = added ? await kit.getByTestId(`table-tab-${added.id}`).getAttribute('aria-current') : null
    step('shows the table made from files', current === 'page')
  })

  // 17. Active table controls stay readable in dark mode.
  // The host opens the file at one of its tables (`document.view`), then reveals its dashboard
  // and another table (`document/reveal`): the tree's table and dashboard children.
  await test('opens at the view the host names and reveals others', async () => {
    const [tasks, people] = VIEWS.tables
    const current = (testId) => kit.getByTestId(testId).getAttribute('aria-current')
    await page.evaluate(async ({ bytes, view }) => {
      const binary = atob(bytes)
      const data = new Uint8Array(binary.length)
      for (let index = 0; index < binary.length; index += 1) data[index] = binary.charCodeAt(index)
      await window.devHost.open('Base.ktable', data.buffer, { view })
    }, { bytes: VIEWS.bytes, view: { path: `tables/${people}` } })
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.startsWith('Base.ktable open in '), null, { timeout: 60000 })
    const opened = await until(async () => (await current(`table-tab-${people}`)) === 'page')
    const dashboardTab = await kit.getByTestId(`dashboard-tab-${VIEWS.dashboard}`).isVisible()
    await page.evaluate((view) => window.devHost.connection().reveal(view), { path: `dashboards/${VIEWS.dashboard}` })
    const dashboard = await until(async () => (await current(`dashboard-tab-${VIEWS.dashboard}`)) === 'page' && (await kit.getByTestId('dashboard-editor-pane').isVisible()))
    await page.evaluate((view) => window.devHost.connection().reveal(view), { path: `tables/${tasks}` })
    const table = await until(async () => (await current(`table-tab-${tasks}`)) === 'page' && (await editor().isVisible()))
    // A view the kit does not know changes nothing.
    await page.evaluate(() => window.devHost.connection().reveal({ path: 'records/1' }))
    await page.waitForTimeout(200)
    const kept = (await current(`table-tab-${tasks}`)) === 'page'
    step('opens at the view the host names and reveals others', opened && dashboardTab && dashboard && table && kept, JSON.stringify({ opened, dashboardTab, dashboard, table, kept }))
  })

  await test('keeps active controls readable in dark mode', async () => {
    await open('Tasks.ktable', SMALL)
    await page.evaluate(() => window.devHost.setScheme('dark'))
    const dark = await until(() => frame().evaluate(() => document.documentElement.classList.contains('dark')))
    step('follows the host into dark mode', dark)
    const freeze = kit.getByTestId('ktable-toolbar-freeze')
    await freeze.click()
    await kit.getByTestId('ktable-toolbar-freeze-menu').getByRole('radio').nth(1).check()
    await until(async () => /is-active/.test(await freeze.getAttribute('class')))
    const read = () => frame().evaluate(() => {
      // The editor's theme colours are the host's tokens mixed with transparent at Tailwind's opacity
      // (`text-primary`, `bg-primary/20`), which browsers give as `color(srgb r g b / a)`: read them
      // as rgb()/rgba() in 0-255 channels, as a plain colour is.
      const channels = (text) => {
        const mixed = /^color\(srgb ([\d.e-]+) ([\d.e-]+) ([\d.e-]+)(?: \/ ([\d.]+))?\)$/.exec(text)
        if (!mixed) return text
        const rgb = mixed.slice(1, 4).map((value) => Math.round(Number(value) * 255)).join(', ')
        return mixed[4] === undefined ? `rgb(${rgb})` : `rgba(${rgb}, ${Number(mixed[4])})`
      }
      const read = (selector) => {
        const style = getComputedStyle(document.querySelector(selector))
        return { background: channels(style.backgroundColor), foreground: channels(style.color) }
      }
      const root = getComputedStyle(document.documentElement)
      return {
        primary: root.getPropertyValue('--primary').trim(),
        primaryForeground: root.getPropertyValue('--primary-foreground').trim(),
        brand: root.getPropertyValue('--brand').trim(),
        brandForeground: root.getPropertyValue('--brand-foreground').trim(),
        activeTable: { background: read('.table-kit-sidebar-item[data-selected]').background, foreground: read('.table-kit-sidebar-item[data-selected] > .table-kit-sidebar-row').foreground },
        freeze: read('[data-testid="ktable-toolbar-freeze"]'),
        addRecord: read('.data-inline-add-record-button'),
      }
    })
    // Add record is a Tessera primary button: the Table kit's brand (kit.json ui.brand) for the scheme,
    // which the host's theme hands as its primary tokens and the editor's variables take.
    const expected = {
      primary: '#3fd1bf',
      primaryForeground: '#000000',
      brand: '#3fd1bf',
      brandForeground: '#000000',
      activeTable: { background: 'rgba(63, 209, 191, 0.2)', foreground: 'rgb(63, 209, 191)' },
      freeze: { background: 'rgba(63, 209, 191, 0.2)', foreground: 'rgb(63, 209, 191)' },
      addRecord: { background: 'rgb(63, 209, 191)', foreground: 'rgb(0, 0, 0)' },
    }
    // The controls' colors ease in (transition-colors): read them once they settle.
    let colors = null
    await until(async () => JSON.stringify((colors = await read())) === JSON.stringify(expected), 30)
    step('keeps active controls readable in dark mode', /is-active/.test(await freeze.getAttribute('class')) && JSON.stringify(colors) === JSON.stringify(expected), JSON.stringify(colors))
    await page.evaluate(() => window.devHost.setScheme('light'))
  })

  // A file added to a record is kept in the host's asset store, and the cell names it as
  // `kition-asset:<sha256>` (the file holds no bytes). Gallery covers are decoded as the grid's
  // thumbnails are: a GIF shows its first frame, an SVG (which no browser's createImageBitmap
  // reads) is drawn by the engine, and a HEIC shows in every browser (WebKit decodes it, the engine
  // where the browser cannot).
  await test("a gallery card's cover is decoded as the grid's thumbnails", async () => {
    await page.evaluate(async (bytes) => {
      const binary = atob(bytes)
      const data = new Uint8Array(binary.length)
      for (let index = 0; index < binary.length; index += 1) data[index] = binary.charCodeAt(index)
      await window.devHost.open('Covers.ktable', data.buffer, {})
    }, COVERS.bytes)
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.startsWith('Covers.ktable open in '), null, { timeout: 60000 })
    // Each picture added to its record from the record's drawer.
    for (const [index, picture] of COVERS.pictures.entries()) {
      await kit.locator('.data-inline-gallery').getByText(`Cover ${index + 1}`, { exact: true }).first().click()
      const drawer = kit.getByTestId('ktable-record-drawer')
      await drawer.waitFor()
      await drawer.locator('input[type="file"]').first().setInputFiles(picture)
      await drawer.getByText(picture.name).first().waitFor({ timeout: 10000 })
      await kit.getByTestId('ktable-record-drawer-close').click()
      await drawer.waitFor({ state: 'detached' }).catch(() => undefined)
    }
    const values = (await records(COVERS.tableId)).map((record) => record.values[COVERS.field] ?? [])
    const named = values.every((value, index) => value.length === 1 && value[0].name === COVERS.pictures[index].name && /^kition-asset:[0-9a-f]{64}$/.test(value[0].url))
    step('a file added to a record is an asset the host keeps, named by its hash', values.length === 3 && named, JSON.stringify(values))
    const covers = kit.locator('.data-inline-gallery canvas[data-ktable-gallery-cover]')
    const drawn = await until(async () => (await kit.locator('.data-inline-gallery canvas[data-ktable-gallery-cover="drawn"]').count()) === 3, 100)
    /** The cover's pixel at (`fx`, `fy`) of its picture. */
    const pixel = (index, fx, fy) => covers.nth(index).evaluate((canvas, [fx, fy]) => [...canvas.getContext('2d').getImageData(Math.floor(canvas.width * fx), Math.floor(canvas.height * fy), 1, 1).data], [fx, fy])
    const near = (a, b) => a.length === 4 && b.every((value, i) => Math.abs(a[i] - value) <= 24)
    const svg = await pixel(0, 0.5, 0.5)
    const gif = await pixel(1, 0.5, 0.5)
    await page.waitForTimeout(300)
    const gifLater = await pixel(1, 0.5, 0.5)
    const heic = [await pixel(2, 0.25, 0.5), await pixel(2, 0.75, 0.5)]
    const sizes = await covers.evaluateAll((canvases) => canvases.map((canvas) => [canvas.width, canvas.height]))
    step(
      "a gallery card's cover is decoded as the grid's thumbnails",
      drawn && near(svg, [40, 170, 60, 255]) && near(gif, [40, 170, 60, 255]) && near(gifLater, [40, 170, 60, 255]) && near(heic[0], [220, 30, 30, 255]) && near(heic[1], [30, 30, 220, 255]),
      JSON.stringify({ drawn, svg, gif, gifLater, heic, sizes }),
    )
  })

  // The frame's top bar is every kit's: its menus on the left (File, Edit, Insert, View, in that
  // order; no file name: the host's tab names the document) and the frame's own at its right end
  // (Save), with no tables, Add table or Undo and Redo of the kit's in it. The tables and dashboards
  // are a sidebar left of the records, New table last in it; the editor's one row of views and tools
  // starts right under the top bar, with no row of the kit's own between. Many tables scroll in the
  // sidebar and New table stays in it. At 700 px the sidebar starts hidden, and its toggle shows it.
  await test('the menus fill the top bar and the tables sit in the sidebar', async () => {
    await open('Tasks.ktable', SMALL)
    const layout = () =>
      kit.locator('[data-testid="table-top-bar"]').evaluate((bar) => {
        const doc = bar.ownerDocument
        const find = (testId) => doc.querySelector(`[data-testid="${testId}"]`)
        const box = (testId) => find(testId)?.getBoundingClientRect() ?? null
        // The menus, then the frame's own end (the save state, Ask Agent, More).
        const menus = ['table-menu-File', 'table-menu-Edit', 'table-menu-Insert', 'table-menu-View', 'table-more']
        const inBar = menus.map((testId) => (find(testId) && bar.contains(find(testId)) ? testId : `${testId} (missing)`))
        const order = menus.map(find)
        const inOrder = order.every((element, index) => element && (index === 0 || order[index - 1].compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING))
        // Nothing of the kit's own in the top bar.
        const notInBar = ['table-tabs', 'table-add', 'table-undo', 'table-redo', 'table-sidebar'].filter((testId) => find(testId) && bar.contains(find(testId)))
        // File is the bar's first control.
        const first = bar.querySelector('button')?.getAttribute('data-testid') === 'table-menu-File'
        const top = bar.getBoundingClientRect()
        const sidebar = box('table-sidebar')
        const toolbar = box('ktable-view-bar')
        const list = find('table-tabs')
        const add = box('table-add')
        return {
          inBar,
          inOrder,
          notInBar,
          first,
          names: doc.querySelectorAll('[data-testid="table-title"]').length,
          under: toolbar ? Math.round(toolbar.top - top.bottom) : null,
          sidebarUnder: sidebar ? Math.round(sidebar.top - top.bottom) : null,
          sidebarWidth: sidebar ? Math.round(sidebar.width) : null,
          sidebarLeft: sidebar && toolbar ? sidebar.right <= toolbar.left + 0.5 && sidebar.left <= 1 : false,
          // New table sits in the panel's head, above the list.
          listed: list ? Boolean(find('table-sidebar')?.contains(find('table-add'))) && [...list.querySelectorAll('[data-testid^="table-tab-"]')].length : 0,
          addInView: add && sidebar ? add.top >= sidebar.top && add.bottom <= sidebar.bottom + 0.5 : false,
          scrolls: list ? list.scrollHeight > list.clientHeight + 1 : null,
          // Hidden, the panel is gone and the toolbar starts with » and the table switcher.
          collapsed: !find('table-sidebar') && Boolean(find('table-switcher')) && Boolean(find('ktable-view-bar')?.contains(find('table-sidebar-toggle'))),
        }
      })
    const placedBar = (seen) => seen.inBar.every((testId) => !testId.endsWith('(missing)')) && seen.inOrder && seen.notInBar.length === 0 && seen.first && seen.names === 0 && seen.under === 0
    const wide = await layout()
    step(
      'the menus are in the top bar, the tables in a sidebar on the left, the toolbar right under the bar',
      placedBar(wide) && wide.sidebarUnder === 0 && wide.sidebarWidth >= 180 && wide.sidebarWidth <= 220 && wide.sidebarLeft && wide.listed === 1 && wide.addInView && !wide.collapsed,
      JSON.stringify(wide),
    )
    // Many tables in a short window: they scroll in the sidebar, New table stays in it.
    const before = (await tables()).length
    await run(Array.from({ length: 30 }, (_, index) => ({ command: 'table.add', params: { title: `A long table name ${index + 1}` } })))
    await until(async () => (await kit.locator('[data-testid^="table-tab-"]').count()) >= before + 30)
    const size = page.viewportSize()
    await page.setViewportSize({ width: size.width, height: 600 })
    await page.waitForTimeout(300)
    const many = await layout()
    step('many tables scroll in the sidebar and New table stays in it', placedBar(many) && many.listed === before + 30 && many.scrolls === true && many.addInView, JSON.stringify(many))
    // At 700 px the sidebar starts hidden: the records keep the room; its toggle shows it.
    await page.setViewportSize({ width: 700, height: size.height })
    await page.waitForTimeout(300)
    const narrow = await layout()
    await kit.getByTestId('table-sidebar-toggle').click()
    await until(async () => (await kit.getByTestId('table-tabs').count()) === 1)
    const shown = await layout()
    await kit.getByTestId('table-sidebar-toggle').click()
    await page.setViewportSize(size)
    await page.waitForTimeout(300)
    const back = await layout()
    step(
      'at 700 px the sidebar starts hidden and its toggle shows it; wide again, it shows',
      placedBar(narrow) && narrow.collapsed && narrow.listed === 0 && shown.listed === before + 30 && !shown.collapsed && placedBar(back) && !back.collapsed,
      JSON.stringify({ narrow, shown, back }),
    )
  })

  // The sidebar's « hides it entirely; the toolbar's » and the table switcher take its place, and
  // the choice holds when a file opens again.
  await test('the sidebar hides and stays hidden', async () => {
    await open('Tasks.ktable', SMALL)
    await kit.getByTestId('table-sidebar-toggle').click()
    const hidden = await until(async () => (await kit.getByTestId('table-sidebar').count()) === 0 && (await kit.getByTestId('table-tabs').count()) === 0 && (await kit.getByTestId('table-switcher').count()) === 1)
    // The switcher lists every table and switches to one.
    await kit.getByTestId('table-switcher').click()
    const listed = await kit.locator('[data-testid^="table-switch-"]').count()
    await kit.locator('[data-testid^="table-switch-"]').first().click()
    const width = listed
    await open('Tasks.ktable', SMALL)
    const kept = (await kit.getByTestId('table-sidebar').count()) === 0 && (await kit.getByTestId('table-switcher').count()) === 1
    // View ▸ Tables and dashboards shows it again.
    await menuRow('View', 'control:sidebar')
    const shown = await until(async () => (await kit.getByTestId('table-tabs').count()) === 1)
    await open('Tasks.ktable', SMALL)
    const keptShown = (await kit.getByTestId('table-tabs').count()) === 1
    step('the sidebar hides entirely, the toolbar switcher lists the tables, it stays hidden in the next file, and View shows it', hidden && width > 0 && kept && shown && keptShown, JSON.stringify({ hidden, listed: width, kept, shown, keptShown }))
  })

  // A table's ⋯ in the sidebar renames it (in its row) and deletes it (after asking); the last
  // table cannot be deleted.
  await test('the sidebar renames and deletes a table', async () => {
    await page.evaluate(async (bytes) => {
      const binary = atob(bytes)
      const data = new Uint8Array(binary.length)
      for (let index = 0; index < binary.length; index += 1) data[index] = binary.charCodeAt(index)
      await window.devHost.open('Base.ktable', data.buffer, {})
    }, VIEWS.bytes)
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.startsWith('Base.ktable open in '), null, { timeout: 60000 })
    const [tasks, people] = VIEWS.tables
    await kit.getByTestId(`table-tab-${people}`).click()
    await kit.getByTestId(`table-more-${people}`).click()
    await kit.getByTestId(`table-rename-row-${people}`).click()
    const field = kit.getByTestId(`table-rename-${people}`)
    await field.fill('Team')
    await field.press('Enter')
    const renamed = await until(async () => (await tables()).find((table) => table.id === people)?.title === 'Team')
    const shownName = await until(async () => (await kit.getByTestId(`table-tab-${people}`).textContent()) === 'Team')
    await kit.getByTestId(`table-more-${people}`).click()
    await kit.getByTestId(`table-delete-row-${people}`).click()
    await kit.getByTestId('confirm-btn').filter({ hasText: 'Delete table' }).click()
    const deleted = await until(async () => !(await tables()).some((table) => table.id === people))
    const moved = await until(async () => (await kit.getByTestId(`table-tab-${tasks}`).getAttribute('aria-current')) === 'page' && (await kit.getByTestId(`table-tab-${people}`).count()) === 0)
    await kit.getByTestId(`table-more-${tasks}`).click()
    const lastKept = await kit.getByTestId(`table-delete-row-${tasks}`).isDisabled()
    await page.keyboard.press('Escape')
    step('the sidebar renames and deletes a table, and keeps the last one', renamed && shownName && deleted && moved && lastKept, JSON.stringify({ renamed, shownName, deleted, moved, lastKept }))
  })

  // The menus run on the table shown: Insert ▸ New record adds one, Edit ▸ Undo takes it back,
  // View ▸ Filter… opens the filter's panel, View ▸ Row height ▸ Tall changes the view's rows (and
  // is checked), View lists the views, and Insert ▸ New dashboard makes a dashboard and shows it.
  await test('the menus run on the table shown', async () => {
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const count = async () => (await records(table.id)).length
    const before = await count()
    await menuRow('Insert', 'control:new-record')
    const added = await until(async () => (await count()) === before + 1)
    await until(() => kit.getByTestId('table-undo').isEnabled())
    const from = await mark()
    await menuRow('Edit', 'command:edit.undo')
    const undone = await until(async () => (await count()) === before)
    // The menu's Undo runs the frame's Undo, as the toolbar's button does.
    const undoSent = (await sent(from)).filter((call) => /^(edit|history)\.undo$/.test(call.command)).length >= 1
    step('Insert ▸ New record adds a record and Edit ▸ Undo takes it back', added && undone && undoSent, JSON.stringify({ added, undone, undoSent }))
    await menuRow('View', 'control:filter')
    const filter = await until(() => kit.getByTestId('ktable-toolbar-filter-menu').isVisible())
    await page.keyboard.press('Escape')
    await until(async () => (await kit.getByTestId('ktable-toolbar-filter-menu').count()) === 0)
    step('View ▸ Filter… opens the filter panel', filter)
    await menuRow('View', 'control:row-height-tall', 'Row height')
    const tall = await until(async () => (await tables())[0].views[0].config?.rowHeight === 'tall', 100)
    await kit.getByTestId('table-menu-View').click()
    await kit.locator('[data-kit-ui-id="menu:View/Row height"]').first().hover()
    const checked = await kit.locator('.kui-popover [data-kit-ui-id="control:row-height-tall"]').first().getAttribute('aria-checked')
    const viewRow = await kit.locator(`.kui-popover [data-testid="table-view-row-${table.views[0].id}"]`).count()
    await page.keyboard.press('Escape')
    await page.keyboard.press('Escape')
    step('View ▸ Row height ▸ Tall sets the rows and is checked; View lists the views', tall && checked === 'true' && viewRow === 1, JSON.stringify({ tall, checked, viewRow, config: (await tables())[0].views[0].config }))
    await menuRow('Insert', 'control:new-dashboard')
    const made = await until(async () => (await engine('dashboard.list')).items.length === 1, 100)
    const [dashboard] = (await engine('dashboard.list')).items
    // The host's run names the dashboard as an agent does (`dashboard:<key>`); its tab, by its key.
    const key = dashboard?.id.replace(/^dashboard:/, '')
    const shown = await until(async () => (await kit.getByTestId(`dashboard-tab-${key}`).getAttribute('aria-current')) === 'page' && (await kit.getByTestId('dashboard-editor-pane').isVisible()))
    step('Insert ▸ New dashboard makes a dashboard and shows it', made && shown && dashboard?.sourceTable === table.id, JSON.stringify({ made, shown, dashboard: dashboard && { id: dashboard.id, title: dashboard.title, source: dashboard.sourceTable } }))
  })

  // The frame's status bar holds the editor's footer (the record count) as its status text, and
  // the document's state (unsaved, edited by the agent) beside it (KitCommon CM-S3). Escape that
  // closes a menu of the records (a column's) is the menu's alone.
  await test('the status bar holds the footer', async () => {
    await open('Tasks.ktable', SMALL)
    const bar = kit.locator('.kui-status-bar')
    step('the frame draws its status bar, the footer in it', (await bar.count()) === 1 && (await kit.locator('.kui-status-bar .data-inline-footer').count()) === 1 && (await kit.locator('.data-inline-footer').count()) === 1)
    // An agent's write, in the form an agent is offered.
    const [read] = (await page.evaluate(() => window.devHost.connection().ai.inspect())).details.tables
    await run([{ command: 'record.add', params: { table: read.id, records: [{ values: { [read.fields.find((field) => field.name === 'title').id]: 'Unsaved row' } }] } }])
    const shown = await until(async () => (await kit.locator('.kui-status-bar [data-testid="table-unsaved"], .kui-status-bar [data-testid="table-agent-edited"]').count()) > 0)
    step('the status bar shows the document state', shown)
    const box = await stage().boundingBox()
    await page.mouse.click(box.x + 458, box.y + 16)
    const menu = kit.getByTestId('ktable-column-header-menu')
    const opened = await until(async () => (await menu.count()) === 1)
    await page.keyboard.press('Escape')
    const closed = await until(async () => (await menu.count()) === 0)
    step('Escape closes a column menu', opened && closed && (await kit.getByTestId('table-tabs').count()) === 1 && (await kit.locator('.data-inline-footer').count()) === 1, JSON.stringify({ opened, closed }))
  })

  // A viewer loads a table: a read-only session runs the editor's reads, which the command ids put
  // in `file.*` (`file.get`, flagged `mutates: false`), and draws the records.
  await test('a viewer loads a table and its records', async () => {
    await page.goto(`${origin}/dev.html?locale=en-US&role=viewer`)
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
    await open('Tasks.ktable', SMALL)
    // The editor's own reads of this frame, answered by the engine (a refused one never reaches it).
    const reads = await sent(0, 'file.get')
    const [table] = await tables()
    const listed = await records(table.id)
    step(
      'a viewer loads a table and its records',
      reads.length > 0 && reads.every((call) => call.ok === true) && listed.length > 0 && listed[0].values.title === 'Phase 2 wrap',
      JSON.stringify({ reads: reads.map((call) => call.ok), records: listed.length, first: listed[0]?.values.title }),
    )
  })

  // A record's history survives closing the document: the file holds none, the host keeps a
  // snapshot per checkpoint (Kit UI protocol 7m), and the engine tells the record's history before
  // the session from the differences between consecutive checkpoints, by each later one's author
  // and at its time (feature table.records.history-kept). The host records a checkpoint with each
  // save, as Kition does, by an author of its own, so what the record's history panel shows is
  // checked against what the host recorded, through the editor's own reads of the checkpoints
  // (web/src/App.tsx: listCheckpoints, then readCheckpoint of each). Last: the page is the
  // development host with the KDM state and checkpoints from here on.
  await test('a record keeps its history and authors across saves and reloads', async () => {
    await page.goto(`${origin}/dev.html?locale=en-US&kdm-state=1&checkpoints=1`)
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
    await open('Tasks.ktable', SMALL)
    const [table] = await tables()
    const first = (await records(table.id))[0]
    const title = table.fields.find((field) => field.isPrimary)
    /** Types `text` over the first record's title, as a person does. */
    const retitle = async (from, text) => {
      await stage().click({ position: { x: 145, y: 48 } })
      await stage().dblclick({ position: { x: 145, y: 48 } })
      await editorShown()
      await editorHolds(from)
      await cellEditor().fill(text)
      await page.keyboard.press('Enter')
      await until(async () => (await records(table.id))[0].values.title === text)
    }
    /**
     * Saves, records the host's checkpoint of the save (by `author`), and opens the document again
     * as its last save left it, with its KDM state. Answers whether it saved and the checkpoint the
     * host recorded.
     */
    const saveAndReload = async (text, author) => {
      const saved = await page.evaluate(() => window.devHost.connection().save())
      const checkpoint = await page.evaluate((author) => window.devHost.recordCheckpoint({ origin: 'save', author }), author)
      await page.evaluate(() => window.devHost.reload())
      await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes('Tasks.ktable open in '), null, { timeout: 60000 })
      await editor().waitFor({ timeout: 30000 })
      await until(async () => (await records(table.id))[0]?.values.title === text)
      return { saved: saved.saved, checkpoint }
    }
    /** The host's checkpoints, oldest first, each with its snapshot (base64), as the engine takes them. */
    const checkpoints = () =>
      page.evaluate(async (path) => {
        const history = window.devHost.history
        const encode = (bytes) => {
          let binary = ''
          for (const byte of new Uint8Array(bytes)) binary += String.fromCharCode(byte)
          return btoa(binary)
        }
        const points = []
        for (const checkpoint of history.checkpoints(path).slice(0, 10).reverse()) {
          const { snapshot } = await history.handlers().checkpoints.read({ path, id: checkpoint.id })
          points.push({ version: checkpoint.version, time: checkpoint.time, ...(checkpoint.author ? { author: checkpoint.author } : {}), snapshot: encode(snapshot) })
        }
        return points
      }, 'Tasks.ktable')
    const history = async () => (await engine('record.history', { tableId: table.id, recordId: first.id, checkpoints: await checkpoints() })).items
    const edits = (items) =>
      items.filter((entry) => entry.action === 'update' && entry.fieldId === title.id).map((entry) => [entry.before, entry.after, entry.actor])
    // The host's checkpoint of the file as it opened.
    const opened = await saveAndReload(first.values.title, 'user:opened')
    await retitle(first.values.title, 'Reviewed')
    const [session] = edits(await history())
    step('the session tells the edit and its author', session?.[1] === 'Reviewed' && typeof session?.[2] === 'string' && session[2].length > 0, JSON.stringify(session))
    // Each later save is recorded by another author than the session's, so an author shown is the host's.
    const once = await saveAndReload('Reviewed', 'user:ada')
    await retitle('Reviewed', 'History kept')
    const twice = await saveAndReload('History kept', 'agent:helper')
    const recorded = [twice.checkpoint, once.checkpoint]
    const listed = edits(await history())
    step(
      'after two saves and reloads the record history lists both edits with their authors',
      opened.saved && once.saved && twice.saved && JSON.stringify(listed) === JSON.stringify([['Reviewed', 'History kept', recorded[0]?.author], [first.values.title, 'Reviewed', recorded[1]?.author]]),
      JSON.stringify({ saved: [opened.saved, once.saved, twice.saved], listed, recorded }),
    )
    // The record's history panel, as a person opens it: Space on the record opens it, History
    // lists what the editor read from the host's checkpoints, newest first.
    await stage().click({ position: { x: 145, y: 48 } })
    await page.keyboard.press(' ')
    // History is a Tessera Disclosure (1a5197c): its trigger button opens it.
    const toggle = kit.locator('.data-inline-record-history .kui-disclosure-trigger')
    await toggle.waitFor({ timeout: 10000 })
    await toggle.click()
    const items = kit.locator('.data-inline-record-history-item')
    await until(async () => (await items.count()) >= 2, 100)
    const shown = await items.evaluateAll((nodes) =>
      nodes.map((node) => {
        const text = (selector) => node.querySelector(selector)?.textContent ?? null
        return {
          action: node.querySelector('.data-inline-record-history-action')?.className.replace(/.*--/, '') ?? null,
          before: text('.data-inline-record-history-before'),
          after: text('.data-inline-record-history-after'),
          actor: text('.data-inline-record-history-actor'),
          time: text('.data-inline-record-history-time'),
        }
      }),
    )
    // Formatted in the editor's frame, whose time zone the panel uses (the test's process may have another).
    const times = await frame().evaluate((recorded) => recorded.map((checkpoint) => (checkpoint ? new Date(checkpoint.time).toLocaleString('en-US') : null)), recorded)
    const when = (checkpoint) => times[recorded.indexOf(checkpoint)] ?? null
    const expected = [
      { action: 'update', before: 'Reviewed', after: 'History kept', actor: recorded[0]?.author, time: when(recorded[0]) },
      { action: 'update', before: first.values.title, after: 'Reviewed', actor: recorded[1]?.author, time: when(recorded[1]) },
    ]
    step(
      'the history panel shows both edits newest first, each at the time and by the author the host recorded',
      recorded.every((checkpoint) => checkpoint?.author && checkpoint.time > 0) && recorded[0].time !== recorded[1].time && JSON.stringify(shown) === JSON.stringify(expected),
      JSON.stringify({ shown, expected }),
    )

    // The record menu opens the same history directly, including the saved edits.
    await kit.getByTestId('ktable-record-drawer-close').click()
    await stage().click({ button: 'right', position: { x: 145, y: 48 } })
    await kit.getByTestId('ktable-record-menu').getByRole('menuitem', { name: 'Show history' }).click()
    await items.first().waitFor()
    step('Show history opens the clicked record with its history expanded',
      (await toggle.getAttribute('aria-expanded')) === 'true' && (await items.first().textContent()).includes('History kept'))
  })
} catch (error) {
  failures += 1
  console.log(`FAIL ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  if (errors.length) {
    failures += 1
    console.log(`FAIL page errors:\n${errors.slice(0, 8).join('\n')}`)
  }
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)
