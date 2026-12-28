// KitCommon 1.0's shared editor test on the table's sample, through the development host:
// node tests/common.mjs [chromium|webkit]. kition-base's `checkCommonEditor`
// (`@kition/base/dev-host/common-smoke`) checks what the editor frame draws for every kit: the status
// bar, the export button and Mod+Shift+E opening the export dialog with the manifest's formats and
// Cancel before Export, the File menu's rows in their order, and the command palette. A records
// table has no zoom and no find over cell text, so neither is checked. It runs once the table is
// open: the frame draws the export button and binds its key only when the engine's command list
// (with file.export) has arrived. Prints PASS or FAIL per step. Run it with no HTTP proxy set: the
// dev server is on loopback.
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { checkCommonEditor } from '@kition/base/dev-host/common-smoke'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
}
try {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto(`${origin}/dev.html?modes=menus&locale=en-US`)
  const kit = await (await page.waitForSelector('#kit')).contentFrame()
  // The table is open and its commands are in: the footer counts the records, and File ▸ Export is there.
  await kit.locator('.data-inline-footer').filter({ hasText: /\d+ records?/ }).first().waitFor({ state: 'visible', timeout: 60000 })
  await kit.locator('.kui-frame-top [data-kit-ui-id="menu:File"]').first().click()
  await kit.locator('.kui-popover [data-kit-ui-id="menu:File/Export"]').first().waitFor({ state: 'visible', timeout: 30000 })
  await kit.locator('.kui-app').first().press('Escape')
  const results = await checkCommonEditor(kit, { exports: manifest.exports.length })
  for (const result of results) step(`${manifest.id} ${result.step}`, result.ok, result.detail)
  // The File menu is there, with Import…, Export ▸ (the table has two formats) and Properties… (CM-S1), and Properties… opens
  // the shared properties dialog with the table's facts (CM-S10).
  await kit.locator('.kui-frame-top [data-kit-ui-id="menu:File"]').first().click()
  const rows = await kit.locator('.kui-popover [role="menuitem"]').evaluateAll((items) => items.map((row) => (row.querySelector('.kui-menu-label')?.textContent ?? row.textContent ?? '').trim()))
  step('the File menu has Import…, Export ▸ and Properties…', ['Import…', 'Properties…'].every((label) => rows.some((row) => row.startsWith(label))) && rows.includes('Export'), JSON.stringify(rows))
  await kit.locator('.kui-popover [role="menuitem"]').filter({ hasText: 'Properties…' }).first().click()
  const facts = kit.getByRole('dialog').filter({ hasText: 'Records' })
  const shown = await facts.first().waitFor({ state: 'visible', timeout: 10000 }).then(() => true, () => false)
  step('Properties… shows the table\'s facts', shown && (await facts.first().textContent()).includes('Tables'), shown ? await facts.first().textContent() : 'no dialog')
  await kit.locator('.kui-app').first().press('Escape')
  step('no page errors', errors.length === 0, errors.join(' | '))
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)
