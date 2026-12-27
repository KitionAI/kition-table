// Export in a real browser, through the development host: node tests/export.mjs [chromium|webkit]
// The frame's export dialog (KitCommon CM-F: File ▸ Export ▸ by format) asks the
// engine for each table's file (`file.export`, base64) and the host writes it as a new file beside
// the document (`host/write` mode `export`): the editor says it exported only when the host
// answers, names the file the host wrote, and shows the host's error in the dialog when it refuses.
// "All tables" writes one file a table. The agent's export command answers the same bytes. Build
// the engine first (pnpm engine).
import fs from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'

const engineDir = new URL('../public/engine/', import.meta.url)
const sdk = await import(new URL('kition_table_kit.js', engineDir).href)
await sdk.default({ module_or_path: fs.readFileSync(new URL('kition_table_kit_bg.wasm', engineDir)) })
/** A document whose first table is "People" (Ada, Countess; Grace) and, with `second`, a table "Places" (Paris). */
function fixture(name, second) {
  const doc = sdk.TableDocument.create(name, 0, 0)
  const call = (method, params = {}) => {
    const answer = JSON.parse(doc.call(method, JSON.stringify(params)))
    if (answer.error) throw new Error(`${method}: ${JSON.stringify(answer.error)}`)
    return answer.result
  }
  const table = call('file.get').tables[0]
  const primary = (of) => of.fields.find((field) => field.id === of.primaryField).name
  call('table.set', { tableId: table.id, title: 'People' })
  for (const title of ['Ada, Countess', 'Grace']) call('record.add', { tableId: table.id, values: { [primary(table)]: title } })
  let places = null
  if (second) {
    places = call('table.add', { title: 'Places' })
    call('record.add', { tableId: places.id, values: { [primary(places)]: 'Paris' } })
  }
  doc.markSaved()
  const bytes = Buffer.from(doc.save()).toString('base64')
  doc.free()
  return { bytes, places: places?.id ?? null }
}
const TEAM = fixture('Team.ktable', false)
const ATLAS = fixture('Atlas.ktable', true)

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage()
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 150) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const names = () => page.evaluate(() => [...window.devHost.files.keys()])
// A workspace file's bytes as UTF-8 text, or null while it is not there.
const text = (name) =>
  page.evaluate((file) => {
    const found = window.devHost.files.get(file)
    return found ? new TextDecoder().decode(found.bytes) : null
  }, name)
const toasts = (level) => kit.locator(`.kui-toast[data-level=${level}]`).allTextContents().then((all) => all.join(' | '))

async function open(name, bytes) {
  await page.evaluate(
    async ({ name, bytes }) => {
      const binary = atob(bytes)
      const data = new Uint8Array(binary.length)
      for (let index = 0; index < binary.length; index += 1) data[index] = binary.charCodeAt(index)
      await window.devHost.open(name, data.buffer)
    },
    { name, bytes },
  )
  await page.waitForFunction((name) => document.getElementById('status')?.textContent?.startsWith(`${name} open in `), name, { timeout: 60000 })
  await kit.locator('.data-inline-footer').filter({ hasText: /\d+ records/ }).waitFor({ timeout: 30000 })
}

const dialog = kit.getByTestId('table-export-dialog')

/** Opens File ▸ Export ▸ (the format's row), which opens the export dialog, and chooses `format` (and `scope`) in it. */
async function exportMenu() {
  await kit.getByTestId('table-menu-File').click()
  await kit.getByTestId('table-file-export-menu').hover()
}
async function choose(format, scope) {
  await exportMenu()
  await kit.getByTestId(`table-file-export-${format}`).click()
  await dialog.waitFor({ timeout: 10000 })
  await kit.getByTestId(`table-export-dialog-format-${format}`).click()
  if (scope) await kit.getByTestId(`table-export-dialog-scope-${scope}`).click()
}

// The files the next export adds to the workspace: Export in the dialog, then what the host wrote.
async function exportedAll(format, scope, count = 1, stem) {
  const before = new Set(await names())
  await choose(format, scope)
  if (stem !== undefined) await dialog.getByRole('textbox', { name: 'File name' }).fill(stem)
  await kit.getByTestId('table-export-dialog-export').click()
  let added = []
  await until(async () => {
    added = (await names()).filter((name) => !before.has(name) && name.endsWith(`.${format}`))
    return added.length >= count || (await kit.getByTestId('table-export-dialog-error').count()) > 0
  })
  return added
}
const exported = async (format, scope) => (await exportedAll(format, scope))[0] ?? null

try {
  await page.goto(`${origin}/dev.html?locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  // The sample's grid draws before the first file is opened over it, as a person sees the page
  // before choosing one: its grid asks for Inter just after the host says the sample is open, and
  // WebKit refuses a fetch started while the frame is already loading again, as a page error
  // (".../resources/fonts/<sha256>.ttf due to access control checks").
  await kit.getByTestId('table-grid').waitFor({ timeout: 30000 })
  if (!(await until(() => kit.getByTestId('table-grid').evaluate((grid) => Boolean(grid.__ktableGrid?.view.currentAxes) && grid.__ktableGrid.view.complete()), 600))) throw new Error('the sample grid did not draw')
  await open('Team.ktable', TEAM.bytes)

  // File ▸ Export ▸ has a row for each format of kit.json `exports` (CSV and Markdown).
  await exportMenu()
  const formats = await Promise.all(['csv', 'md'].map((format) => kit.getByTestId(`table-file-export-${format}`).isVisible()))
  await page.keyboard.press('Escape')
  await page.keyboard.press('Escape')
  step('File ▸ Export offers every format', formats.every(Boolean), JSON.stringify(formats))

  const csv = await exported('csv', 'table')
  const csvText = csv ? await text(csv) : null
  step('Export as CSV writes Team.csv through the host', csv === 'Team.csv' && csvText?.includes('"Ada, Countess"') && csvText.includes('Grace'), `${csv}: ${csvText} ${await toasts('error')}`)
  await until(async () => (await toasts('success')).includes('Team.csv'))
  step('says it exported, naming the file the host wrote', (await toasts('success')).includes('Team.csv'), await toasts('success'))

  const md = await exported('md', 'table')
  const mdText = md ? await text(md) : null
  step('Export as Markdown writes Team.md through the host', md === 'Team.md' && mdText?.startsWith('|') && mdText.includes('Ada, Countess'), `${md}: ${mdText}`)

  // A second CSV: the host never replaces a file, and the editor names the one it chose.
  const again = await exported('csv', 'table')
  await until(async () => (await toasts('success')).includes('Team 2.csv'))
  step('a second export is the new file the host names', again === 'Team 2.csv' && (await toasts('success')).includes('Team 2.csv'), `${again} ${await toasts('success')}`)

  // The host refuses the write: the editor shows its error and claims nothing.
  await page.evaluate(() => {
    window.devHost.files.set = () => {
      throw new Error('the workspace disk is full')
    }
  })
  const before = (await names()).length
  const successes = (await toasts('success')).split(' | ').filter((toast) => toast.startsWith('Exported')).length
  await choose('csv', 'table')
  await kit.getByTestId('table-export-dialog-export').click()
  const refusal = kit.getByTestId('table-export-dialog-error')
  await until(async () => ((await refusal.count()) ? (await refusal.textContent()).includes('the workspace disk is full') : false))
  const said = (await refusal.count()) ? await refusal.textContent() : ''
  step('the host\'s refusal shows as the export\'s error, in the dialog', said.includes('the workspace disk is full'), said)
  step('and no file is written, nor success claimed', (await names()).length === before && (await toasts('success')).split(' | ').filter((toast) => toast.startsWith('Exported')).length <= successes)
  await kit.getByTestId('table-export-dialog-cancel').click()
  await page.evaluate(() => {
    delete window.devHost.files.set
  })

  // The agent's export (kit.json `agent.export`): the open editor runs the engine's command, which
  // answers the file for the host to write.
  const agent = await page.evaluate(async () => (await window.devHost.connection().ai.run([{ command: 'file.export', params: { format: 'csv' } }], false)).completed[0].result)
  // `csvText` is without the UTF-8 mark (TextDecoder takes one off): the file has exactly one.
  const marked = Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from(csvText)]).toString('base64')
  step('the agent\'s export command answers the CSV bytes, one UTF-8 mark before them', agent?.extension === 'csv' && agent.data === marked, JSON.stringify(agent).slice(0, 160))
  const dirty = await page.evaluate(() => window.devHost.changes.filter((state) => state.dirty).length)
  step('exporting does not change the table', dirty === 0, `${dirty} dirty changes`)

  // A document of several tables: the file names the table shown.
  await open('Atlas.ktable', ATLAS.bytes)
  await kit.getByTestId(`table-tab-${ATLAS.places}`).click()
  await kit.locator('.data-inline-footer').filter({ hasText: /1 record/ }).waitFor({ timeout: 30000 })
  const places = await exported('csv', 'table')
  const placesText = places ? await text(places) : null
  step('one table of several is named in the new file', places === 'Atlas - Places.csv' && placesText?.includes('Paris') && !placesText.includes('Grace'), `${places}: ${placesText}`)

  // All tables: one file a table, each named after the document and the table, and one notice.
  const all = (await exportedAll('md', 'all', 2)).sort()
  const people = all.includes('Atlas - People.md') ? await text('Atlas - People.md') : null
  await until(async () => (await toasts('success')).includes('Exported 2 files'))
  step('All tables writes one file a table', JSON.stringify(all) === JSON.stringify(['Atlas - People.md', 'Atlas - Places.md']) && people?.includes('Grace') && !people.includes('Paris'), `${JSON.stringify(all)}: ${people}`)
  step('and says how many it wrote', (await toasts('success')).includes('Exported 2 files'), await toasts('success'))

  const named = await exportedAll('csv', 'table', 1, 'Travel.v2')
  step('the typed name replaces the whole suggested name for one table',
    named.length === 1 && named[0] === 'Travel.v2.csv' && await text(named[0]) === placesText, JSON.stringify(named))

  const renamed = (await exportedAll('md', 'all', 2, 'Directory')).sort()
  const requested = await page.evaluate(() => window.devHost.exportNames.slice(-2).sort())
  const expected = ['Directory - People.md', 'Directory - Places.md']
  step('the host receives the typed stem and both table suffixes',
    JSON.stringify(requested) === JSON.stringify(expected) && JSON.stringify(renamed) === JSON.stringify(expected), JSON.stringify({ requested, renamed }))
  step('each renamed file holds its own table',
    await text(expected[0]) === people && (await text(expected[1]))?.includes('Paris'))

  await open('Team/People.ktable', TEAM.bytes)
  const nested = await exported('md', 'table')
  step('the host writes the Markdown bytes beside a nested document', nested === 'Team/People.md' && await text(nested) === mdText, nested)

  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${error.stack ?? error}`)
} finally {
  await browser.close()
  await server.close()
}
console.log(failures ? `${failures} failed (${which})` : `all passed (${which})`)
process.exit(failures ? 1 : 0)
