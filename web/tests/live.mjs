// Real editor input and the SDK overlay, with an ordered batch from a second Wasm engine.
import assert from 'node:assert/strict'
import { launch, nodeEngine, startServer } from './gridPage.mjs'

const { server, origin } = await startServer()
const browser = await launch(process.argv[2])
const page = await browser.newPage()
try {
  await page.goto(origin + '/dev.html?locale=en-US&replica=1&live=1&leases=1&presence=1')
  const kit = page.frameLocator('#kit')
  const grid = kit.locator('[data-ktable-grid-stage]')
  const input = kit.locator('textarea[data-ktable-grid-input]')
  await grid.waitFor()
  const wire = await page.evaluate(async () => {
    const c = window.devHost.connection()
    if (!c.live) throw new Error('Table must negotiate live-editing')
    const base = await c.replica.exportChanges(new ArrayBuffer(0))
    return { snapshot: [...new Uint8Array(base.changes)], blobs: [...new Uint8Array(base.blobs)] }
  })
  const sdk = await nodeEngine()
  const remote = sdk.TableDocument.openWithReplica('Sample.ktable', new Uint8Array(), Uint8Array.from(wire.snapshot), Uint8Array.from(wire.blobs))
  await page.evaluate(() => window.devHost.connection().live.start(0))
  remote.startLive(0n)
  await grid.dblclick({ position: { x: 145, y: 48 } })
  await page.waitForFunction(() => Boolean(window.devHost.presences.at(-1)?.caret))
  const shared = await page.evaluate(() => window.devHost.presences.at(-1))
  assert.ok(shared.selection.length)
  const read = (command, params = {}) => JSON.parse(remote.call(command, JSON.stringify(params))).result
  const table = read('file.get').tables[0]
  const records = read('record.list', { tableId: table.id }).items
  const primary = table.fields.find(f => f.is_primary)
  const before = await input.evaluate(el => {
    el.value = 'new composition'
    el.setSelectionRange(1, 4)
    el.dispatchEvent(new CompositionEvent('compositionstart', {bubbles:true, data:'新'}))
    return [el.value, el.selectionStart, el.selectionEnd]
  })
  read('record.set', {tableId:table.id, recordId:records[1].id, values:{[primary.name]:'ordered peer edit'}})
  const batch = remote.exportLive()
  await page.evaluate(bytes => window.devHost.connection().live.receive(1, Uint8Array.from(bytes).buffer, new ArrayBuffer(0)), [...batch])
  assert.deepEqual(await input.evaluate(el => [el.value, el.selectionStart, el.selectionEnd, el === document.activeElement]), [...before, true])
  await input.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', {bubbles:true})))
  await input.press('Escape')
  const peer = { principal:'peer-1', name:'Ada', color:'#bd4776' }
  // The selection's scope is the lease on that cell under its table.
  const held = { scope:shared.selection[0], holder:{principalId:peer.principal, name:peer.name, color:peer.color, self:false} }
  for (const scheme of ['light','dark']) {
    await page.evaluate(s => window.devHost.setScheme(s), scheme)
    for (const kind of ['caret','selection','lease']) {
      await page.evaluate(({kind, peer, held, shared}) => window.devHost.setPeers([{
        ...peer, selection:kind === 'selection' ? shared.selection : [],
        ...(kind === 'caret' && {caret:shared.caret}),
      }], kind === 'lease' ? [held] : []), {kind,peer,held,shared})
      const mark = kit.locator('[data-mark="' + kind + '"]').first()
      await mark.waitFor({state:'visible'})
      if (kind === 'caret') assert.equal(await mark.locator('.kui-collaborator-flag').textContent(), 'Ada')
      const screenshot = await mark.screenshot()
      const pixels = await page.evaluate(async b64 => {
        const img = new Image()
        img.src = 'data:image/png;base64,' + b64
        await img.decode()
        const canvas = document.createElement('canvas')
        canvas.width = img.width
        canvas.height = img.height
        const ctx = canvas.getContext('2d')
        ctx.drawImage(img,0,0)
        const data = ctx.getImageData(0,0,img.width,img.height).data
        let found = 0
        for (let i = 0; i < data.length; i += 4) {
          if (data[i] === 189 && data[i+1] === 71 && data[i+2] === 118) found++
        }
        return found
      }, screenshot.toString('base64'))
      assert.ok(pixels >= 4, scheme + ' ' + kind + ' paints the assigned colour')
    }
    await page.emulateMedia({media:'print'})
    assert.ok(await kit.locator('[data-mark="lease"]').first().isHidden())
    await page.emulateMedia({media:'screen'})
  }
  const version = () => page.evaluate(async () => [...new Uint8Array(await window.devHost.connection().replica.version())])
  const beforeRefusal = await version()
  await grid.dblclick({position:{x:145,y:48}})
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('Ada'))
  assert.equal(await input.evaluate(el => el.style.pointerEvents), 'none')
  assert.deepEqual(await version(), beforeRefusal)
  assert.equal(await page.locator('#status').locator('[style]').first().evaluate(el => getComputedStyle(el).color), 'rgb(189, 71, 118)')
  await grid.dblclick({position:{x:145,y:88}})
  await page.waitForFunction(() => window.devHost.presences.at(-1)?.caret?.object !== undefined && document.querySelector('#kit').contentDocument.querySelector('textarea[data-ktable-grid-input]').style.pointerEvents === 'auto')
  remote.free()
} finally {
  await browser.close()
  await server.close()
}
