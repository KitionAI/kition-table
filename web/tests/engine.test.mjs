// The built engine (public/engine) from Node, through the JavaScript interface the editor's worker
// uses: requests answer as Kition's runtime routes do, saves reopen, and two copies of one file
// exchange changes. Build the engine first (pnpm engine).
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import { fileURLToPath, pathToFileURL } from 'node:url'

const engine = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'public', 'engine')
const sdk = await import(pathToFileURL(path.join(engine, 'kition_table_kit.js')).href)
await sdk.default({ module_or_path: fs.readFileSync(path.join(engine, 'kition_table_kit_bg.wasm')) })
const { TableDocument } = sdk

/** The file's bytes as a host saves them. */
const saved = (doc) => doc.save()
const call = (doc, method, params = {}) => JSON.parse(doc.call(method, JSON.stringify(params)))
const firstTable = (doc) => call(doc, 'file.get').result.tables[0]
const titles = (doc) => {
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  return call(doc, 'record.list', { tableId: table.id }).result.items.map((record) => record.values[primary])
}
const add = (doc, title) => {
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  return call(doc, 'record.add', { tableId: table.id, values: { [primary]: title } })
}

test('a new table has the starter table, and a write answers its change', () => {
  const doc = TableDocument.create('Tasks.ktable', 0, 0)
  assert.equal(firstTable(doc).fields.length, 3)
  assert.equal(doc.dirty, false)
  const answer = add(doc, 'Ada')
  assert.equal(answer.change.origin, 'person:kit')
  assert.equal(answer.change.recordsUpserted.length, 1)
  assert.equal(doc.dirty, true)
  assert.equal(call(doc, 'history.state').result.canUndo, true)
  doc.free()
})

test('saved bytes reopen with the edits, the same KDM state, and pass as a kit module document', () => {
  const doc = TableDocument.create('Tasks.ktable', 0, 0)
  add(doc, 'Ada')
  const bytes = doc.save()
  assert.equal(doc.dirty, true)
  doc.markSaved()
  assert.equal(doc.dirty, false)
  const reopened = TableDocument.open('Tasks.ktable', bytes)
  assert.deepEqual(titles(reopened), ['Ada'])
  assert.equal(reopened.docId, doc.docId)
  assert.equal(reopened.hasKdmState, true)
  assert.equal(TableDocument.contractVersion(), 1)
  assert.throws(() => TableDocument.open('Tasks.ktable', new Uint8Array([1, 2, 3])))
  doc.free()
  reopened.free()
})

test('opening a file and the reads the editor makes on load leave it saved', () => {
  const doc = TableDocument.open('Sample.ktable', fs.readFileSync(path.join(engine, '..', 'sample', 'Sample.ktable')))
  assert.equal(doc.dirty, false)
  const revision = doc.revision
  const opened = call(doc, 'file.get').result
  call(doc, 'history.state')
  call(doc, 'dashboard.list')
  for (const table of opened.tables) {
    call(doc, 'record.list', { tableId: table.id, limit: 200, offset: 0 })
    for (const view of table.views) {
      call(doc, 'tableView.listFields', { tableId: table.id, viewId: view.id })
      call(doc, 'record.list', { tableId: table.id, viewId: view.id })
      // What the editor sends back for a view it only opened: the config as it read it.
      call(doc, 'tableView.set', { tableId: table.id, viewId: view.id, config: view.config })
    }
  }
  assert.equal(doc.revision, revision)
  assert.equal(doc.dirty, false)
  assert.equal(call(doc, 'history.state').result.canUndo, false)
  doc.free()
})

test('an edit makes the document unsaved, and undo back to the saved state saved again', () => {
  const doc = TableDocument.open('Tasks.ktable', saved(TableDocument.create('Tasks.ktable', 0, 0)))
  add(doc, 'Ada')
  assert.equal(doc.dirty, true)
  call(doc, 'history.undo')
  assert.equal(doc.dirty, false)
  call(doc, 'history.redo')
  assert.equal(doc.dirty, true)
  doc.save()
  doc.markSaved()
  call(doc, 'history.undo')
  assert.equal(doc.dirty, true)
  call(doc, 'history.redo')
  assert.equal(doc.dirty, false)
  doc.free()
})

test('attachments are put into the file, read back, and synced to a copy beside their change', () => {
  const doc = TableDocument.create('Photos.ktable', 0, 0)
  add(doc, 'Beach')
  const table = firstTable(doc)
  const files = call(doc, 'field.add', { tableId: table.id, title: 'Files', kind: 'attachment' }).result.name
  const bytes = doc.save()
  const left = TableDocument.open('Photos.ktable', bytes)
  const right = TableDocument.open('Photos.ktable', bytes)
  doc.free()

  const picture = new Uint8Array(300).map((_, index) => (index * 7) % 256)
  picture.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
  const attachment = call(left, 'attachment.add', { tableId: table.id, name: 'beach.png', mimeType: 'image/png', data: Buffer.from(picture).toString('base64') }).result
  assert.match(attachment.url, /^kition-blob:[0-9a-f]{64}$/)
  const hash = attachment.url.slice('kition-blob:'.length)
  assert.equal(attachment.sha256, hash)
  const record = call(left, 'record.list', { tableId: table.id }).result.items[0]
  call(left, 'record.set', { tableId: table.id, recordId: record.id, values: { [files]: [attachment] } })
  const read = call(left, 'attachment.get', { hash }).result
  assert.deepEqual(new Uint8Array(Buffer.from(read.data, 'base64')), picture)
  assert.equal(read.mimeType, 'image/png')

  // What a relay does: the blobs the changes name go first, then the changes.
  const since = right.version()
  const blobs = left.blobsSince(since)
  assert.ok(blobs.length > picture.length)
  assert.deepEqual(left.blobs(), blobs)
  right.addBlobs(blobs)
  assert.equal(JSON.parse(right.importChanges(left.exportChanges(since))).kind, 'full')
  assert.deepEqual(call(right, 'record.list', { tableId: table.id }).result.items[0].values[files], [attachment])
  assert.deepEqual(new Uint8Array(Buffer.from(call(right, 'attachment.get', { hash }).result.data, 'base64')), picture)
  // Saved, the copy keeps the bytes.
  const reopened = TableDocument.open('Photos.ktable', right.save())
  assert.equal(call(reopened, 'attachment.get', { hash }).result.sizeBytes, picture.length)
  left.free()
  right.free()
  reopened.free()
})

test('a large table opens, pages, and edits within budget', () => {
  const doc = TableDocument.create('Large.ktable', 0, 0)
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  for (let chunk = 0; chunk < 10; chunk += 1) {
    const records = Array.from({ length: 1000 }, (_, index) => ({ [primary]: `Item ${chunk * 1000 + index}` }))
    call(doc, 'edit.transact', { ops: [{ op: 'records.create', tableId: table.id, at: null, records }] })
  }
  const bytes = doc.save()
  doc.free()
  let started = performance.now()
  const opened = TableDocument.open('Large.ktable', bytes)
  const openMs = performance.now() - started
  started = performance.now()
  const page = call(opened, 'record.list', { tableId: table.id, limit: 200, offset: 5000 }).result
  const pageMs = performance.now() - started
  assert.equal(page.total, 10000)
  assert.equal(page.items.length, 200)
  started = performance.now()
  call(opened, 'edit.transact', { ops: [{ op: 'cells.set', tableId: table.id, records: [{ rowKey: page.items[0].rowKey, values: { [primary]: 'Edited' } }] }] })
  const editMs = performance.now() - started
  // Undo, redo, and a co-editor's change cost what they change, not the table's size.
  started = performance.now()
  call(opened, 'history.undo')
  const undoMs = performance.now() - started
  started = performance.now()
  call(opened, 'history.redo')
  const redoMs = performance.now() - started
  started = performance.now()
  const saved = opened.save()
  const saveMs = performance.now() - started
  // Another KDM state on the same line of changes (the KDM takes changes in order).
  const peer = TableDocument.openWithKdmState('Large.ktable', new Uint8Array(), opened.snapshot(), new Uint8Array())
  const since = opened.version()
  call(peer, 'edit.transact', { ops: [{ op: 'cells.set', tableId: table.id, records: [{ rowKey: page.items[1].rowKey, values: { [primary]: 'From the peer' } }] }] })
  started = performance.now()
  opened.importChanges(peer.exportChanges(since))
  const importMs = performance.now() - started
  assert.equal(call(opened, 'record.list', { tableId: table.id, limit: 1, offset: 5001 }).result.items[0].values[primary], 'From the peer')
  console.log(
    `10,000 records: file ${(bytes.length / 1e6).toFixed(1)} MB, open ${openMs.toFixed(0)} ms, page of 200 ${pageMs.toFixed(0)} ms, edit ${editMs.toFixed(0)} ms, ` +
      `undo ${undoMs.toFixed(0)} ms, redo ${redoMs.toFixed(0)} ms, import ${importMs.toFixed(0)} ms, save ${saveMs.toFixed(0)} ms (${(saved.length / 1e6).toFixed(1)} MB)`,
  )
  assert.ok(openMs < 5000 && editMs < 5000 && undoMs < 5000 && importMs < 5000)
  opened.free()
  peer.free()
})

test('a step run as the agent is the agent’s: the agent’s undo and redo take it back and put it back', () => {
  // The editor's worker runs an agent's step through executeAs (KitModel M12a): without it the
  // step lands in the person's history and `edit.undo` with `scope: agent` finds nothing. The step
  // comes and answers in the published form, as from any agent, and the editor's commands are
  // refused it (regressions/issue-agent-origin-form).
  const doc = TableDocument.create('Tasks.ktable', 0, 0)
  const agent = JSON.stringify(['agent', 'agent:kition', null])
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  const read = JSON.parse(doc.inspect()).tables[0]
  const title = read.fields.find((field) => field.name === primary).id
  assert.equal(typeof doc.executeAs, 'function')
  assert.throws(() => doc.executeAs('record.add', JSON.stringify({ tableId: table.id, values: { [primary]: 'x' } }), agent), /tableId/)
  assert.throws(() => doc.executeAs('record.list', JSON.stringify({ tableId: table.id }), agent), /agent\.editorOnly/)
  const edit = JSON.parse(doc.executeAs('record.add', JSON.stringify({ table: read.id, records: [{ values: { [title]: 'From the agent' } }] }), agent))
  assert.equal(edit.ids.length, 1)
  const { created } = call(doc, 'change.list', { version: '' }).result
  assert.deepEqual(created.map((change) => change.origin), ['agent:agent:kition'])
  assert.deepEqual(titles(doc), ['From the agent'])
  const undone = JSON.parse(doc.executeAs('edit.undo', JSON.stringify({ scope: 'agent' }), agent))
  assert.equal(undone.done, true)
  assert.deepEqual(titles(doc), [])
  const redone = JSON.parse(doc.executeAs('edit.redo', JSON.stringify({ scope: 'agent' }), agent))
  assert.equal(redone.done, true)
  assert.deepEqual(titles(doc), ['From the agent'])
  doc.free()
})

test('file.export answers the table as CSV or Markdown bytes, for the host to write, and changes nothing', () => {
  const doc = TableDocument.create('Team.ktable', 0, 0)
  add(doc, 'Ada, Countess')
  doc.markSaved()
  const table = firstTable(doc)
  const revision = doc.revision
  const csv = JSON.parse(doc.execute('file.export', JSON.stringify({ format: 'csv', tableId: table.id })))
  assert.deepEqual([csv.extension, csv.mime], ['csv', 'text/csv'])
  const text = Buffer.from(csv.data, 'base64').toString('utf8')
  assert.match(text, /"Ada, Countess"/)
  const md = JSON.parse(doc.execute('file.export', JSON.stringify({ format: 'md' })))
  assert.deepEqual([md.extension, md.mime, md.tableId], ['md', 'text/markdown', table.id])
  assert.ok(Buffer.from(md.data, 'base64').toString('utf8').startsWith('|'))
  assert.throws(() => doc.execute('file.export', JSON.stringify({ format: 'pdf' })))
  assert.equal(doc.revision, revision)
  assert.equal(doc.dirty, false)
  doc.free()
})

test('gridOpen and gridSync answer the arrangement as axis bytes the editor reads', () => {
  const doc = TableDocument.create('Tasks.ktable', 0, 0)
  for (const title of ['b', 'a', 'c']) add(doc, title)
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  const ids = (bytes) => {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    assert.equal(String.fromCharCode(...bytes.subarray(0, 4)), 'KTAX')
    return Array.from({ length: view.getUint32(16, true) }, (_, index) => view.getFloat64(32 + index * 8, true))
  }
  const byTitle = Object.fromEntries(call(doc, 'record.list', { tableId: table.id }).result.items.map((record) => [record.values[primary], record.id]))
  const sorted = doc.gridOpen(JSON.stringify({ tableId: table.id, viewId: table.views[0].id, config: { sorts: [{ id: 's', fieldName: primary, direction: 'ascending' }] } }))
  assert.ok(sorted instanceof Uint8Array)
  assert.deepEqual(ids(sorted), [byTitle.a, byTitle.b, byTitle.c])
  assert.equal(doc.gridSync().length, 0)
  call(doc, 'record.set', { tableId: table.id, recordId: byTitle.a, values: { [primary]: 'd' } })
  assert.deepEqual(ids(doc.gridSync()), [byTitle.b, byTitle.c, byTitle.a])
  const stats = JSON.parse(doc.gridStats())
  assert.equal(stats.arrange.count, 1)
  assert.equal(stats.relocate.count, 1)
  doc.free()
})

test('gridClear clears many records from their ids in one undo step', () => {
  const doc = TableDocument.create('Tasks.ktable', 0, 0)
  const table = firstTable(doc)
  const primary = table.fields.find((field) => field.id === table.primaryField).name
  const amount = call(doc, 'field.add', { tableId: table.id, title: 'Amount', kind: 'number' }).result
  const name = (amount.field ?? amount).name
  const records = Array.from({ length: 1500 }, (_, index) => ({ [primary]: `Row ${index}`, [name]: index }))
  call(doc, 'edit.transact', { ops: [{ op: 'records.create', tableId: table.id, at: null, records }] })
  // The made records, by their number (the table starts with records of its own).
  const made = () => call(doc, 'record.list', { tableId: table.id }).result.items.filter((record) => String(record.values[primary]).startsWith('Row '))
  const ids = made().map((record) => record.id)
  assert.equal(ids.length, 1500)
  const answer = JSON.parse(doc.gridClear(JSON.stringify({ tableId: table.id, values: { [name]: null } }), Float64Array.from([...ids.slice(0, 1200), 999_999])))
  assert.equal(answer.result.cleared, 1200)
  assert.equal(answer.change.recordsUpserted.length, 1200)
  const values = () => made().map((record) => record.values[name] ?? null)
  const cleared = values()
  assert.equal(cleared.slice(0, 1200).every((value) => value == null), true)
  assert.deepEqual(cleared.slice(1200, 1203), [1200, 1201, 1202])
  assert.equal(call(doc, 'history.undo').result.done, true)
  assert.deepEqual(values().slice(0, 3), [0, 1, 2])
  doc.free()
})

test('ordered writers keep separate cells, undo a multi-record change and join a byte-identical checkpoint', () => {
  const name = 'Shared.ktable'
  const a = TableDocument.create(name, 0, 0)
  const sessions = [a]
  const peers = []
  let seq = 0n
  const invoke = (doc, method, params) => {
    const reply = call(doc, method, params)
    assert.ok(!reply.error, JSON.stringify(reply))
    return reply.result
  }
  const fork = () => {
    const doc = TableDocument.openWithKdmState(name, a.save(), a.snapshot(), a.blobs())
    peers.push(doc)
    assert.deepEqual(doc.version(), a.version(), 'matching file and snapshot preserve the agreed version')
    assert.deepEqual(doc.snapshot(), a.snapshot(), 'opening must not write')
    assert.equal(doc.dirty, false)
    doc.startLive(seq)
    assert.equal(doc.exportLive().length, 0)
    return doc
  }
  const submit = (writer) => {
    const bytes = writer.exportLive()
    assert.ok(bytes.length > 0)
    seq += 1n
    for (const doc of sessions) {
      if (doc === writer) doc.acceptLive(seq, bytes)
      else doc.receiveLive(seq, bytes)
    }
  }
  try {
    for (const title of ['one', 'two', 'three']) add(a, title)
    a.markSaved()
    const table = firstTable(a)
    const primary = table.fields.find(f => f.isPrimary).name
    const rows = invoke(a, 'record.list', {tableId:table.id}).items
    const set = (doc, edits) => invoke(doc, 'edit.transact', {ops:[{
      op:'cells.set', tableId:table.id, records:edits.map(([index, value]) => ({
        rowKey:rows[index].rowKey, values:{[primary]:value},
      })),
    }]})
    const b = fork()
    a.startLive(seq)
    sessions.push(b)
    set(a, [[0, 'A'], [1, 'AA']])
    set(b, [[2, 'B']])
    submit(a)
    submit(b)
    assert.deepEqual(titles(a), ['A', 'AA', 'B'])
    assert.deepEqual(b.snapshot(), a.snapshot())
    assert.equal(JSON.parse(a.undo()).done, true)
    submit(a)
    for (const doc of sessions) assert.deepEqual(titles(doc), ['one', 'two', 'B'])
    const c = fork()
    sessions.push(c)
    set(c, [[0, 'late']])
    const touched = JSON.parse(a.touchedObjects([c.exportLive()]))
    assert.ok(touched[0].includes(rows[0].rowKey))
    submit(c)
    let seed = 9721
    const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0)
    for (let round = 0; round < 32; round++) {
      for (const [i, doc] of sessions.entries()) {
        set(doc, [[i, String(random())]])
        if (random() % 3 === 0) invoke(doc, 'record.add', {tableId:table.id, values:{[primary]:String(random())}})
      }
      const first = random() % 3
      for (let offset = 0; offset < 3; offset++) submit(sessions[(first + offset) % 3])
    }
    const checkpoint = a.save()
    const justOpened = TableDocument.openWithKdmState(name, checkpoint, a.snapshot(), a.blobs())
    try {
      assert.deepEqual(justOpened.save(), checkpoint, 'cold save before liveStart is identical')
      assert.deepEqual(justOpened.snapshot(), a.snapshot())
      assert.deepEqual(justOpened.blobs(), a.blobs())
    } finally { justOpened.free() }
    const cold = fork()
    for (const doc of [...sessions, cold]) {
      assert.deepEqual(doc.snapshot(), a.snapshot())
      assert.deepEqual(doc.version(), a.version())
      assert.deepEqual(doc.save(), a.save())
      assert.equal(doc.exportLive().length, 0)
    }
  } finally {
    for (const doc of [a, ...peers]) doc.free()
  }
})

test('ordered checkpoint preserves referenced attachments and ignores a local unused upload', () => {
  const a = TableDocument.create('Files.ktable', 0, 0)
  const row = add(a, 'Photo').result
  const field = call(a, 'field.add', {tableId: 1, title: 'Files', kind: 'attachment'}).result
  const b = TableDocument.openWithKdmState('Files.ktable', a.save(), a.snapshot(), a.blobs())
  try {
    a.startLive(0n)
    b.startLive(0n)
    const put = name => call(a, 'attachment.add', {
      tableId: 1, name, mimeType: 'text/plain', data: Buffer.from(name).toString('base64'),
    }).result
    put('unreferenced.txt')
    assert.equal(Buffer.compare(a.save(), b.save()), 0, 'a local unused blob cannot change the agreed file')
    const attachment = put('notes.txt')
    call(a, 'record.set', {tableId: 1, recordId: row.id, values: {[field.name]: [attachment]}})
    const batch = a.exportLive()
    b.addBlobs(a.blobs())
    b.receiveLive(1n, batch)
    a.acceptLive(1n, batch)
    const file = a.save()
    assert.deepEqual(b.save(), file)
    const cold = TableDocument.openWithKdmState('Files.ktable', file, a.snapshot(), a.blobs())
    try {
      const blob = call(cold, 'attachment.get', {hash: attachment.sha256}).result
      assert.equal(blob.name, 'notes.txt')
      assert.equal(blob.mimeType, 'text/plain')
      assert.equal(Buffer.from(blob.data, 'base64').toString(), 'notes.txt')
      assert.deepEqual(cold.save(), file)
      cold.startLive(1n)
      assert.equal(cold.exportLive().length, 0)
      assert.deepEqual(cold.save(), file)
    } finally { cold.free() }
  } finally { b.free(); a.free() }
})

test('live history resolves field choices, view rules and dashboard widgets to their displayed owners', () => {
  const doc = TableDocument.create('History.ktable', 0, 0)
  try {
    const table = firstTable(doc)
    const view = table.views[0]
    const status = table.fields.find(field => field.kind === 'singleSelect')
    call(doc, 'tableView.setSorts', {tableId:table.id, viewId:view.id, items:[{fieldId:status.id,direction:'ascending'}]})
    call(doc, 'dashboard.set', {dashboardId:'summary', title:'Summary', sourceTable:table.id, layout:[], widgets:[{id:'total',kind:'metric',title:'Total'}]})
    const {objects} = JSON.parse(new TextDecoder().decode(doc.snapshot()))
    const byType = kind => Object.keys(objects).find(id => objects[id].$type === kind)
    const ids = ['Base','Choice','Sort','Dashboard','Widget'].map(byType)
    assert.ok(ids.every(Boolean))
    const places = new Map(JSON.parse(doc.collaborationIds(JSON.stringify({tableId:table.id, objects:ids}))).objects)
    assert.deepEqual(ids.map(id => places.get(id)), [
      {document:true}, {field:status.id}, {view:view.id}, {dashboard:'summary'}, {dashboard:'summary', widget:'total'},
    ])
  } finally { doc.free() }
})
