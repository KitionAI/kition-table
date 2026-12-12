// A populated table mounted through the embed API, with the same permissions as a host's viewer.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const engine = await import('../../public/engine/kition_table_kit.js')
await engine.default({ module_or_path: readFileSync(new URL('../../public/engine/kition_table_kit_bg.wasm', import.meta.url)) })
const doc = engine.TableDocument.create('Viewer.ktable', 0, 0)
function call(command, params = {}) {
  const answer = JSON.parse(doc.call(command, JSON.stringify(params)))
  assert.ok(!answer.error, JSON.stringify(answer.error))
  return answer.result
}
const table = call('file.get').tables[0]
const tableId = table.id
for (const field of table.fields.filter(f => !f.isPrimary)) call('field.delete', { tableId, fieldId: field.id })
call('tableView.set', { tableId, viewId: table.views[0].id, title: 'Register' })
for (const [title, type] of [['Files', 'attachment'], ['Done', 'checkbox'], ['Stars', 'rating'], ['Stage', 'singleSelect']]) {
  call('field.add', { tableId, title, kind: type, ...(type === 'singleSelect' ? { options: { choices: ['Ready'] } } : {}) })
}
call('field.add', { tableId, title: 'Website', kind: 'button', options: { label: 'Visit', action: { kind: 'openUrl', url: 'https://example.org/' } } })
for (const type of ['kanban', 'calendar', 'gallery']) call('tableView.add', { tableId, kind: type, title: type })
// A picture is an asset the host keeps: the cell names it by the hash of its bytes (this host keeps
// none, so the preview below shows its name and the controls the permissions allow).
const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>')
const hash = createHash('sha256').update(svg).digest('hex')
const picture = { url: `kition-asset:${hash}`, name: 'proof.svg', mimeType: 'image/svg+xml', sizeBytes: svg.length, sha256: hash }
call('record.add', { tableId, values: { title: 'First delivery', files: [picture], done: true, stars: 3, stage: 'Ready' } })
call('record.add', { tableId, values: { title: 'Second delivery' } })
call('dashboard.set', { dashboardId: 'overview', title: 'Overview', sourceTable: tableId, layout: [], widgets: [] })
const fixture = Buffer.from(doc.save()).toString('base64')
doc.free()

const server = await createServer({ configFile: new URL('../../vite.config.ts', import.meta.url).pathname, server: { host: '127.0.0.1', port: 0 }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (process.argv[2] === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
const errors = []
page.on('pageerror', error => errors.push(error.message))
page.on('dialog', async dialog => { errors.push(dialog.message()); await dialog.dismiss() })
await page.route('**/viewer-host', route => route.fulfill({ contentType: 'text/html', body: '<!doctype html><body style="margin:0;height:100vh"></body>' }))
await page.addInitScript(() => {
  window.drawn = new Set()
  const draw = CanvasRenderingContext2D.prototype.fillText
  CanvasRenderingContext2D.prototype.fillText = function (text, ...args) {
    window.drawn.add(text)
    return draw.call(this, text, ...args)
  }
  window.clipboardWrites = []
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => window.clipboardWrites.push(text) } })
})

async function open(mode = 'view', download = true) {
  await page.goto(origin + '/viewer-host')
  await page.evaluate(async ({ mode, download, fixture }) => {
    const { KitionEmbed } = await import('/node_modules/@kition/sdk/dist/standalone/index.js')
    const bytes = Uint8Array.from(atob(fixture), c => c.charCodeAt(0))
    const log = window.log = { writes: [], creates: [], changed: [], saved: [], notify: [], error: [] }
    const embed = await KitionEmbed.mount(document.body, {
      kit: { id: 'kit.table', url: location.origin }, file: { id: 'table', name: 'Viewer.ktable' },
      locale: 'en-US', permissions: { mode }, display: { permissions: { download, export: true, share: true } },
      ui: { toolbar: 'none' },
      storage: {
        read: async () => ({ bytes: bytes.slice(), version: '1' }), stamp: async () => '1',
        write: async id => { log.writes.push(id); return { version: '2' } },
        create: async name => { log.creates.push(name); return { fileId: name, name, version: '1' } },
      },
    })
    for (const type of ['changed', 'saved', 'notify', 'error']) embed.on(type, value => log[type].push(value))
    await embed.ready()
    const agent = embed.agentPort({ principal: 'agent:reader' })
    let id = 0
    window.tool = async (name, args) => (await agent.handle({ jsonrpc: '2.0', id: ++id, method: 'tools/call', params: { name, arguments: { path: 'Viewer.ktable', ...args } } })).result
  }, { mode, download, fixture })
  const frame = await (await page.waitForSelector('iframe')).contentFrame()
  await frame.waitForFunction(() => window.drawn.has('First delivery'), null, { timeout: 60000 })
  return frame
}

const tool = (name, args) => page.evaluate(([name, args]) => window.tool(name, args), [name, args])
const inspect = async () => (await tool('table_inspect', { preview: false })).structuredContent.document
const absent = async locator => assert.equal(await locator.count(), 0, locator.toString())
/** The first record's primary value, as table_inspect reads it. */
const firstPrimary = document => {
  const table = document.details.tables[0]
  return table.records.records[0].values[table.primaryField]
}
async function clean(before) {
  // Wait past the view settings' debounced save.
  await page.waitForTimeout(650)
  assert.deepEqual(await inspect(), before)
  const log = await page.evaluate(() => window.log)
  assert.deepEqual([log.writes, log.creates, log.saved, log.error], [[], [], [], []])
  assert.ok(log.changed.every(event => !event.dirty && event.revision === before.revision), JSON.stringify(log.changed))
}
const stage = frame => frame.locator('[data-ktable-grid-stage]')
const cell = (frame, x, y, options) => stage(frame).click({ position: { x, y }, ...options })
const editorField = frame => frame.locator('[data-ktable-grid-input]')

async function surface() {
  const frame = await open()
  const before = await inspect()
  assert.equal(before.dirty, false)
  assert.equal(firstPrimary(before), 'First delivery')
  await page.waitForTimeout(650)
  assert.deepEqual(await page.evaluate(() => window.log.notify), [])
  await absent(frame.locator('[role="dialog"], [role="alertdialog"], [role="menu"], .kui-toast'))
  const shown = before.details.tables[0]
  const writes = [{ command: 'record.add', params: { table: shown.id, records: [{ values: { [shown.primaryField]: 'Forbidden' } }] } }]
  for (const draft of [true, false]) assert.equal((await tool('table_run', { steps: writes, draft })).structuredContent.error.code, 'read-only')
  assert.equal((await tool('table_batch', { ops: [{ op: 'set', target: 'root', field: 'title', value: 'Forbidden' }], draft: false })).structuredContent.error.code, 'read-only')

  await absent(frame.locator('.data-inline-add-view, .data-inline-add-record-button, .data-inline-toolbar-group, [data-testid="table-add"], [data-testid^="table-more-"]'))
  // The view's drop-down lists the views alone: no Rename, Duplicate or Delete.
  await frame.getByTestId('ktable-view-switcher').click()
  const viewMenu = frame.getByTestId('ktable-view-menu')
  await viewMenu.waitFor()
  assert.deepEqual((await viewMenu.getByRole('menuitemcheckbox').allTextContents()).map(t => t.trim()), ['Register', 'kanban', 'calendar', 'gallery'])
  await absent(viewMenu.getByRole('menuitem'))
  await page.keyboard.press('Escape')
  await absent(viewMenu)
  await absent(frame.getByText('Double-click a cell to edit'))
  const search = frame.getByTestId('ktable-toolbar-search')
  await search.fill('Second delivery')
  await frame.locator('.data-inline-footer').getByText('1 record', { exact: true }).waitFor()
  await search.fill('')
  await frame.locator('.data-inline-footer').getByText('2 records', { exact: true }).waitFor()
  await frame.getByRole('button', { name: 'Register', exact: true }).press('F2')
  await absent(frame.locator('[data-testid^="data-view-rename-"]'))
  await frame.evaluate(() => window.dispatchEvent(new CustomEvent('kition:data-table-action', { detail: { documentPath: 'Viewer.ktable', action: 'rename' } })))
  await cell(frame, 150, 52, { button: 'right' })
  const menu = frame.getByTestId('ktable-record-menu')
  await menu.waitFor()
  assert.deepEqual((await menu.getByRole('menuitem').allTextContents()).map(t => t.trim()), ['Copy record URL', 'Show history', 'Add to chat'])
  await menu.getByText('Show history').click()
  const drawer = frame.getByTestId('ktable-record-drawer')
  await drawer.waitFor()
  for (const value of ['First delivery', 'Checked', '3 / 5', 'Ready']) {
    await drawer.locator('.data-inline-record-fields').getByText(value, { exact: true }).waitFor()
  }
  await absent(drawer.locator('input, textarea, select, [contenteditable=true], .data-inline-rating-step, .data-inline-ai-cell-regenerate'))
  await absent(drawer.getByRole('button', { name: 'Delete record' }))
  await drawer.getByRole('button', { name: 'Next record' }).click()
  await drawer.getByText('Second delivery', { exact: true }).first().waitFor()
  await frame.getByTestId('ktable-record-drawer-close').click()
  for (const type of ['kanban', 'calendar', 'gallery']) {
    await frame.getByTestId('ktable-view-switcher').click()
    await frame.getByTestId('ktable-view-menu').getByRole('menuitemcheckbox', { name: type, exact: true }).click()
    const view = frame.locator('.data-inline-' + type)
    await view.getByText('First delivery', { exact: true }).first().waitFor()
    await absent(view.locator('.data-inline-kanban-drag-handle, .data-inline-kanban-add, [draggable=true], .data-inline-rating-step, .data-inline-ai-cell-regenerate'))
    await absent(view.getByRole('button', { name: 'New', exact: true }))
  }
  await frame.getByRole('button', { name: 'Overview' }).click()
  await frame.getByTestId('dashboard-editor-pane').waitFor()
  await absent(frame.getByRole('button', { name: 'Customize layout' }))
  assert.ok(await frame.getByRole('button', { name: 'Refresh' }).isEnabled())
  await clean(before)
}

async function grid() {
  const frame = await open()
  const before = await inspect()
  const mod = await frame.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform) ? 'Meta' : 'Control')
  await stage(frame).dblclick({ position: { x: 150, y: 52 } })
  for (const key of ['a', 'F2', 'Enter', 'Delete', 'Backspace', mod + '+x']) await page.keyboard.press(key)
  const nativeCut = await editorField(frame).evaluate(input => {
    const transfer = new DataTransfer()
    input.dispatchEvent(new ClipboardEvent('cut', { bubbles: true, cancelable: true, clipboardData: transfer }))
    const copied = transfer.getData('text/plain')
    transfer.setData('text/plain', 'Forbidden')
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: transfer }))
    transfer.items.add(new File(['unused'], 'dropped.txt'))
    const drop = new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: transfer })
    document.querySelector('[data-ktable-grid-stage]').dispatchEvent(drop)
    if (!drop.defaultPrevented) throw new Error('dropping a file would navigate the viewer')
    return copied
  })
  assert.equal(nativeCut, '')
  await page.keyboard.press(mod + '+c')
  await frame.waitForFunction(() => window.clipboardWrites.length > 0)
  assert.deepEqual(await frame.evaluate(() => window.clipboardWrites), ['First delivery'])
  // The first cell's bottom-right corner, its column edge, and its header are selection surfaces.
  const box = await stage(frame).boundingBox()
  for (const [x, y, targetX, targetY] of [[248, 72, 248, 110], [247, 16, 310, 16], [150, 16, 520, 16]]) {
    await page.mouse.move(box.x + x, box.y + y)
    assert.doesNotMatch(await stage(frame).evaluate(el => el.style.cursor), /crosshair|resize|grab/)
    await page.mouse.down()
    await page.mouse.move(box.x + targetX, box.y + targetY, { steps: 5 })
    await page.mouse.up()
  }
  for (const x of [548, 748, 948]) {
    await cell(frame, x, 52)
    await page.keyboard.press('Enter')
    assert.equal(await editorField(frame).evaluate(input => input.style.pointerEvents), 'none')
    await absent(frame.locator('[role="listbox"], [role="dialog"], [data-ktable-grid-files]'))
  }
  await frame.evaluate(() => { window.open = url => { window.openedUrl = url; return null } })
  await cell(frame, 1148, 52)
  assert.equal(await frame.evaluate(() => window.openedUrl), 'https://example.org/')
  await page.keyboard.press(mod + '+s')
  await clean(before)
}

async function downloads() {
  for (const [mode, allowed] of [['view', false], ['view', true], ['edit', false], ['edit', true]]) {
    const frame = await open(mode, allowed)
    // 24px per row-head control, then two 200px fields, the second holding the attachment.
    const head = mode === 'view' ? 48 : 72
    await cell(frame, head + 400 - 14, 16)
    const menu = frame.getByTestId('ktable-column-header-menu')
    await menu.waitFor()
    assert.equal(await menu.getByText('Download all files', { exact: true }).count(), Number(allowed))
    if (mode === 'view') assert.deepEqual((await menu.getByRole('menuitem').allTextContents()).map(t => t.trim()), [...(allowed ? ['Download all files'] : []), 'Add to chat'])
    await page.keyboard.press('Escape')
    await cell(frame, head + 100, 52)
    await page.keyboard.press('Space')
    const drawer = frame.getByTestId('ktable-record-drawer')
    await drawer.waitFor()
    // Both the editable attachment list and the display-only thumbnails open the same preview.
    await drawer.locator('[data-testid="attachment-thumb"], .data-inline-attachment-chip.is-previewable').first().click()
    await frame.getByTestId('attachment-preview-toolbar').waitFor()
    assert.equal(await frame.getByTestId('attachment-preview-download').count(), Number(allowed))
    assert.ok(await frame.getByTestId('attachment-preview-zoom-in').isEnabled())
    if (mode === 'edit') {
      await frame.getByTestId('attachment-preview-close').click()
      assert.ok(await drawer.getByRole('button', { name: 'Delete record' }).isEnabled())
      await frame.getByTestId('ktable-record-drawer-close').click()
      await stage(frame).dblclick({ position: { x: head + 100, y: 52 } })
      await frame.waitForFunction(() => document.querySelector('[data-ktable-grid-input]').style.pointerEvents === 'auto')
      await frame.waitForFunction(() => document.querySelector('[data-ktable-grid-input]').value === 'First delivery')
      await editorField(frame).fill('Edited delivery')
      await page.keyboard.press('Enter')
      await frame.waitForFunction(() => window.drawn.has('Edited delivery'))
      assert.equal(firstPrimary(await inspect()), 'Edited delivery')
    }
  }
}
try {
  const scenarios = { surface, grid, downloads }
  for (const name of process.argv.length > 3 ? process.argv.slice(3) : Object.keys(scenarios)) {
    await scenarios[name]()
    console.log('PASS', name)
  }
  assert.deepEqual(errors, [])
} finally {
  await browser.close()
  await server.close()
}
