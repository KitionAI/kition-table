// Real editor input and the SDK overlay, with an ordered batch from a second Wasm engine.
import assert from 'node:assert/strict'
import { launch, nodeEngine, startServer } from './gridPage.mjs'

const { server, origin } = await startServer()
const browser = await launch(process.argv[2])
const page = await browser.newPage()
await page.addInitScript(() => {
  const post = MessagePort.prototype.postMessage
  window.kdmStateChanges = 0
  MessagePort.prototype.postMessage = function (message, ...args) {
    // The SDK dev host starts every mount at zero. Supply the cursor saved by this test's transport.
    if (message?.method === 'kdmState/liveStart' && window.checkpointSequence && message.params.seq === 0)
      message = {...message, params:{seq:window.checkpointSequence}}
    if (message?.method === 'kdmState/changed') window.kdmStateChanges++
    if (message?.method === 'document/changed') window.lastChange = message.params
    return post.call(this, message, ...args)
  }
})
try {
  await page.goto(origin + '/dev.html?locale=en-US&kdm-state=1&live=1&leases=1&presence=1')
  const kit = page.frameLocator('#kit')
  const grid = kit.locator('[data-ktable-grid-stage]')
  const input = kit.locator('textarea[data-ktable-grid-input]')
  await grid.waitFor()
  const wire = await page.evaluate(async () => {
    const c = window.devHost.connection()
    if (!c.live) throw new Error('Table must negotiate live-editing')
    const base = await c.kdmState.exportChanges(new ArrayBuffer(0))
    return { snapshot: [...new Uint8Array(base.changes)], blobs: [...new Uint8Array(base.blobs)] }
  })
  const sdk = await nodeEngine()
  const remote = sdk.TableDocument.openWithKdmState('Sample.ktable', new Uint8Array(), Uint8Array.from(wire.snapshot), Uint8Array.from(wire.blobs))
  await page.evaluate(() => window.devHost.connection().live.start(0))
  remote.startLive(0n)
  await grid.dblclick({ position: { x: 145, y: 48 } })
  await page.waitForFunction(() => Boolean(window.devHost.presences.at(-1)?.caret))
  const shared = await page.evaluate(() => window.devHost.presences.at(-1))
  assert.ok(shared.selection.length)
  const read = (command, params = {}) => JSON.parse(remote.call(command, JSON.stringify(params))).result
  const table = read('file.get').tables[0]
  const records = read('record.list', { tableId: table.id }).items
  const primary = table.fields.find(f => f.isPrimary)
  const before = await input.evaluate(el => {
    el.value = 'new composition'
    el.setSelectionRange(1, 4)
    el.dispatchEvent(new CompositionEvent('compositionstart', {bubbles:true, data:'新'}))
    return [el.value, el.selectionStart, el.selectionEnd]
  })
  read('record.set', {tableId:table.id, recordId:records[1].id, values:{[primary.name]:'ordered peer edit'}})
  const batch = remote.exportLive()
  remote.acceptLive(1n, batch)
  await page.evaluate(bytes => window.devHost.connection().live.receive(1, Uint8Array.from(bytes).buffer, new ArrayBuffer(0)), [...batch])
  assert.deepEqual(await input.evaluate(el => [el.value, el.selectionStart, el.selectionEnd, el === document.activeElement]), [...before, true])
  await input.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', {bubbles:true})))
  await input.press('Escape')
  const peer = { principal:'peer-1', name:'Ada', color:'#bd4776' }
  // The selection's scope is the lease on that cell under its table.
  const held = { scope:shared.selection[0], holder:{principalId:peer.principal, name:peer.name, color:peer.color, self:false} }
  const output = () => page.evaluate(async () => {
    const ai = window.devHost.connection().ai
    const exports = []
    for (const format of ['csv', 'md']) {
      const answer = await ai.run([{command:'file.export',params:{format}}], false)
      const result = answer.completed[0].result
      exports.push((typeof result === 'string' ? JSON.parse(result) : result).data)
    }
    exports.push((await ai.preview(256)).png)
    return exports
  })
  const clean = await output()
  assert.ok(clean.every(bytes => typeof bytes === 'string' && bytes.length > 0))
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
    assert.deepEqual(await output(), clean, 'peer marks leave CSV, Markdown and thumbnail bytes alone')
    await page.emulateMedia({media:'print'})
    assert.ok(await kit.locator('[data-mark="lease"]').first().isHidden())
    const paper = kit.locator('.data-inline-grid-canvas')
    const printed = await paper.screenshot()
    await page.evaluate(() => window.devHost.setPeers([], []))
    await kit.locator('[data-mark="lease"]').waitFor({state:'detached'})
    assert.deepEqual(await paper.screenshot(), printed, scheme + ' printed grid bytes')
    await page.evaluate(({peer, held}) => window.devHost.setPeers([peer],[held]), {peer, held})
    await page.emulateMedia({media:'screen'})
  }
  const version = () => page.evaluate(async () => [...new Uint8Array(await window.devHost.connection().kdmState.version())])
  // Each notice replaces the swatch. Resolve it and read its computed color in the
  // same turn so another refusal cannot detach the element between the two.
  const refusalColor = () => page.evaluate(() => getComputedStyle(document.querySelector('#status [style]')).color)
  // The dev host has one status line: the save that follows a change writes over a notice told just
  // before it. So the document is saved before a refusal is read there.
  const saved = () => page.waitForFunction(() => document.querySelector('#kit').contentWindow.lastChange?.dirty === false)
  await saved()
  const beforeRefusal = await version()
  await grid.dblclick({position:{x:145,y:48}})
  await page.waitForFunction(() => document.querySelector('#status').textContent.includes('Ada'))
  assert.equal(await input.evaluate(el => el.style.pointerEvents), 'none')
  assert.deepEqual(await version(), beforeRefusal)
  assert.equal(await refusalColor(), 'rgb(189, 71, 118)')
  await grid.dblclick({position:{x:145,y:88}})
  await page.waitForFunction(() => window.devHost.presences.at(-1)?.caret?.object !== undefined && document.querySelector('#kit').contentDocument.querySelector('textarea[data-ktable-grid-input]').style.pointerEvents === 'auto')
  // Finish a local edit so the notification counter and saved-pair check have a positive control.
  await input.fill('Neighbour edited')
  await input.press('Enter')
  await page.waitForFunction(() => document.querySelector('#kit').contentWindow.kdmStateChanges > 0)
  await page.waitForFunction(async () => (await window.devHost.connection().live.export()).changes.byteLength > 0)
  const localBatch = await page.evaluate(async () => {
    const connection = window.devHost.connection()
    const batch = await connection.live.export()
    await connection.live.accept(2, batch.changes)
    await connection.save()
    return [...new Uint8Array(batch.changes)]
  })
  remote.receiveLive(2n, Uint8Array.from(localBatch))
  const savedVersion = await version()
  await page.evaluate(() => { window.checkpointSequence = 2; return window.devHost.reload() })
  await grid.waitFor()
  assert.deepEqual(await version(), savedVersion)
  assert.equal(await input.evaluate(() => window.kdmStateChanges), 0)
  await page.evaluate(() => window.devHost.connection().live.start(2))
  assert.equal(await page.evaluate(async () => (await window.devHost.connection().live.export()).changes.byteLength), 0)
  await page.evaluate(() => window.devHost.setPeers([], []))
  const sendRemote = async seq => {
    const changes = remote.exportLive()
    assert.ok(changes.length > 0)
    await page.evaluate(({seq, bytes}) => window.devHost.connection().live.receive(seq, Uint8Array.from(bytes).buffer, new ArrayBuffer(0)), {seq, bytes:[...changes]})
    remote.acceptLive(BigInt(seq), changes)
  }
  const box = await grid.boundingBox()
  await page.mouse.move(box.x + 145, box.y + 48)
  await page.mouse.down()
  await page.mouse.move(box.x + 145, box.y + 88, {steps:4})
  await page.waitForFunction(() => window.devHost.presences.at(-1)?.selection.length === 2)
  const selected = () => page.evaluate(() => window.devHost.presences.at(-1).selection)
  const dragging = await selected()
  const viewport = () => grid.evaluate(el => [el.scrollLeft, el.scrollTop, window.visualViewport.scale])
  const beforeLayout = await viewport()
  read('edit.transact', {ops:[{op:'records.create', tableId:table.id, at:{before:records[0].rowKey}, records:[{[primary.name]:'Ahead of drag'}]}]})
  await sendRemote(3)
  await kit.locator('.data-inline-footer').filter({hasText:/4 records/}).waitFor()
  assert.deepEqual(await selected(), dragging)
  assert.deepEqual(await viewport(), beforeLayout)
  await page.mouse.up()
  await grid.dblclick({position:{x:145,y:88}})
  await page.waitForFunction(() => document.querySelector('#kit').contentDocument.querySelector('textarea[data-ktable-grid-input]').style.pointerEvents === 'auto')
  const erased = (await selected())[0]
  assert.ok(erased.includes(records[0].rowKey))
  await input.fill('Uncommitted draft')
  read('record.delete', {tableId:table.id,recordId:records[0].id})
  await sendRemote(4)
  await kit.getByText('The edited cell is no longer in this view. Your draft was closed.').first().waitFor()
  assert.equal(await input.evaluate(el => el.style.pointerEvents), 'none')
  await page.waitForFunction(() => window.devHost.presences.at(-1)?.selection.length === 0)
  assert.equal(await page.evaluate(async () => (await window.devHost.connection().live.export()).changes.byteLength), 0)
  // An agent's step on the cell Ada edits is refused as the person's double click is: her name
  // and colour, and nothing changed. Its step on a cell nobody holds runs.
  const agentRun = steps => page.evaluate(async steps => {
    try { return await window.devHost.connection().ai.run(steps, false) } catch (e) { return { error:String(e?.message ?? e), data:e?.data ?? null } }
  }, steps)
  assert.ok(held.scope.includes(records[0].rowKey))
  const adaEdits = { ...held, scope:held.scope.replace(records[0].rowKey, records[1].rowKey) }
  await page.evaluate(({peer, adaEdits}) => window.devHost.setPeers([peer],[adaEdits]), {peer, adaEdits})
  await saved()
  const beforeAgent = await version()
  // The agent names the record and the field by the ids it reads.
  const agentField = JSON.parse(remote.inspect()).tables.flatMap(read => read.fields).find(field => field.name === primary.name).id
  const agentSet = (record, text) => [{command:'record.set', params:{records:[{id:'record:' + record.rowKey, values:{[agentField]:text}}]}}]
  const agentRefused = await agentRun(agentSet(records[1], 'agent overwrite'))
  assert.ok(agentRefused.error, 'the held cell refuses the agent step: ' + JSON.stringify(agentRefused))
  await page.waitForFunction(() => /Ada is editing this part of the document, so the agent's edit was not made/.test(document.querySelector('#status').textContent))
    .catch(async error => {
      const status = await page.locator('#status').textContent()
      throw new Error(`the refused agent step did not name Ada in the status bar (status: ${JSON.stringify(status)}; refusal: ${JSON.stringify(agentRefused)})`, { cause:error })
    })
  assert.equal(await refusalColor(), 'rgb(189, 71, 118)')
  assert.deepEqual(await version(), beforeAgent, 'the refused agent step changed nothing')
  const agentGranted = await agentRun(agentSet(records[2], 'agent neighbour'))
  assert.equal(agentGranted.completed?.length, 1, 'a cell nobody holds takes the agent step: ' + JSON.stringify(agentGranted))
  assert.notDeepEqual(await version(), beforeAgent)
  await page.evaluate(() => window.devHost.setPeers([], []))
  remote.free()

  await page.goto(origin + '/dev.html?locale=en-US&role=viewer&kdm-state=1&presence=1')
  await grid.waitFor()
  await grid.click({position:{x:145,y:48}})
  await page.waitForFunction(() => window.devHost.presences.at(-1)?.selection?.length === 1)
  const viewerCell = await selected()
  assert.deepEqual(viewerCell, shared.selection, 'a viewer shares the selected durable cell')
  await page.evaluate(({peer, object}) => window.devHost.connection().historyAuthors.show([{author:peer,objects:[object]}]),
    {peer, object:records[0].rowKey})
  const outline = kit.locator('[data-mark="history"]').first()
  await outline.waitFor({state:'visible'})
  assert.equal(await outline.evaluate(el => getComputedStyle(el).outlineColor), 'rgb(189, 71, 118)')
  await page.evaluate(() => window.devHost.connection().historyAuthors.clear())
  await outline.waitFor({state:'detached'})
} finally {
  await browser.close()
  await server.close()
}
