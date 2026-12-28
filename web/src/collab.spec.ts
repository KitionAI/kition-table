// Co-editing in the editor: it declares the KDM state, a viewer's session refuses every write the
// table makes and lets every read through, and changes another KDM state of the document makes on
// the same line of changes reach the table editor through the data source. Over the built engine
// (public/engine: `pnpm engine` first).
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { editsDocument } from '@kition/base/editor'
import { beforeAll, describe, expect, it, vi } from 'vitest'
import { CAPABILITIES } from './capabilities'
import { READS, createWorkerTableDataSource, type TableEngineAccess } from './dataSource'

type Doc = {
  execute(command: string, params: string): string
  commands(): string
  inspect(): string
  takeImported(): string
  version(): Uint8Array
  exportChanges(since: Uint8Array): Uint8Array
  importChanges(changes: Uint8Array): string
  blobsSince(since: Uint8Array): Uint8Array
  addBlobs(blobs: Uint8Array): void
  blobs(): Uint8Array
  snapshot(): Uint8Array
  save(): Uint8Array
  readonly revision: bigint | number
  free(): void
}
type DocClass = {
  create(name: string, width: number, height: number): Doc
  open(name: string, bytes: Uint8Array): Doc
  openWithKdmState(name: string, bytes: Uint8Array, snapshot: Uint8Array, blobs: Uint8Array): Doc
}

const engine = path.resolve(__dirname, '..', 'public', 'engine')
let TableDocument: DocClass

beforeAll(async () => {
  const sdk = await import(/* @vite-ignore */ pathToFileURL(path.join(engine, 'kition_table_kit.js')).href)
  await sdk.default({ module_or_path: fs.readFileSync(path.join(engine, 'kition_table_kit_bg.wasm')) })
  TableDocument = sdk.TableDocument
})

/** The engine as the session gives it to the data source. */
function access(doc: Doc): TableEngineAccess {
  return {
    run: async (command, params) => doc.execute(command, JSON.stringify(params)),
    invoke: async <T,>(name: string) => (doc as unknown as Record<string, () => T>)[name]!.call(doc),
    revision: () => Number(doc.revision),
  }
}

/** What the sync relay does: the blobs the changes name, then the changes. */
function relay(from: Doc, to: Doc) {
  const since = to.version()
  to.addBlobs(from.blobsSince(since))
  to.importChanges(from.exportChanges(since))
}

describe('co-editing a table', () => {
  it('declares the KDM state, which a co-editing host needs to relay the document', () => {
    expect(CAPABILITIES).toContain('kdm-state')
    expect(CAPABILITIES).toContain('ai')
  })

  it("refuses every write in a viewer's session and lets the editor's reads through", () => {
    const doc = TableDocument.create('Tasks.ktable', 0, 0)
    const commands = JSON.parse(doc.commands()) as Array<{ id: string; mutates?: boolean }>
    expect(commands.length).toBeGreaterThan(40)
    for (const command of commands) {
      const method = command.id
      // The read-only rules every editor runs under refuse exactly what the engine says edits.
      expect([command.id, editsDocument(command)]).toEqual([command.id, command.mutates === true])
      if (READS.has(method)) expect([command.id, editsDocument(command)]).toEqual([command.id, false])
    }
    const byId = new Map(commands.map((command) => [command.id, command]))
    // The edit a viewer tries in Kition One's case, and the ones the grid makes.
    for (const id of ['record.add', 'record.set', 'record.delete', 'field.add', 'table.delete', 'edit.undo']) {
      expect([id, editsDocument(byId.get(id)!)]).toEqual([id, true])
    }
    for (const method of READS) expect([method, byId.has(method)]).toEqual([method, true])
    doc.free()
  })

  it("hears another KDM state's records once they are imported, and not its own", async () => {
    const bytes = TableDocument.create('Tasks.ktable', 0, 0).save()
    const ann = TableDocument.open('Tasks.ktable', bytes)
    // Bob's KDM state follows Ann's line of changes (the KDM takes changes in order).
    const bob = TableDocument.openWithKdmState('Tasks.ktable', new Uint8Array(), ann.snapshot(), ann.blobs())
    const source = createWorkerTableDataSource(access(bob), 'Tasks.ktable')
    const heard: unknown[] = []
    source.onChange(1, (event) => heard.push(event))
    source.observe(Number(bob.revision))

    // Ann's edit arrives.
    ann.execute('record.add', JSON.stringify({ tableId: 1, values: { title: 'Ann wrote this' } }))
    relay(ann, bob)
    source.observe(Number(bob.revision))
    await vi.waitFor(() => expect(heard).toHaveLength(1))
    const event = heard[0] as { type: string; change: { documentPath: string; origin: string; recordsUpserted: unknown[] } }
    expect(event.type).toBe('changed')
    expect(event.change.documentPath).toBe('Tasks.ktable')
    expect(event.change.origin).toBe('import:sync')
    expect(event.change.recordsUpserted).toHaveLength(1)

    // Bob's own edit through the editor: nothing more to hear.
    await source.records.create({ documentId: 1, tableId: 1, values: { title: 'Bob wrote this' } } as never)
    source.observe(Number(bob.revision))
    expect(heard).toHaveLength(1)

    // And Bob's edit reaches Ann: both show both records.
    relay(bob, ann)
    const titles = async (doc: Doc) => {
      const page = JSON.parse(doc.execute('record.list', JSON.stringify({ tableId: 1 }))).result as { items: Array<{ values: { title: string } }> }
      return page.items.map((record) => record.values.title).sort()
    }
    expect(await titles(ann)).toEqual(['Ann wrote this', 'Bob wrote this'])
    expect(await titles(bob)).toEqual(await titles(ann))
    ann.free()
    bob.free()
  })

  it('reads the table again when the document was opened anew (the room arrived after the file)', () => {
    const doc = TableDocument.create('Tasks.ktable', 0, 0)
    const source = createWorkerTableDataSource(access(doc), 'Tasks.ktable')
    const heard: Array<{ type: string }> = []
    source.onChange(1, (event) => heard.push(event as { type: string }))
    source.observe(3)
    source.reopened(0)
    expect(heard).toEqual([{ type: 'resync' }])
    doc.free()
  })
})

it('guards complete writes on the two KDM states by record, field and table identity', async () => {
  const { TableCollaboration, LeaseRefused } = await import('./collaboration')
  const { kitLeases } = await import('@kition/base/editor')
  const a = TableDocument.create('Shared.ktable', 0, 0)
  const run = (doc: Doc, method: string, params: Record<string,unknown> = {}) => JSON.parse(doc.execute(method,JSON.stringify(params))).result
  const row = run(a,'record.add',{tableId:1,values:{title:'one'}})
  const other = run(a,'record.add',{tableId:1,values:{title:'two'}})
  const table = run(a,'file.get').tables[0]
  const field = table.fields.find(f => f.name === 'title')
  const b = TableDocument.openWithKdmState('Shared.ktable',a.save(),a.snapshot(),a.blobs())
  const notices = []
  let broadcast
  const host = {
    init:{capabilities:['lease'],document:{}},
    notify:n => notices.push(n),
    peer:{on:(_key,fn) => { broadcast = fn }, request:async (method,params) => method === 'host/leases' ? {leases:[]} : {lease:{scope:params.scope,holder:{principalId:'self',name:'Self',self:true}}}},
  } as any
  const session = new TableCollaboration(host, params => JSON.parse((b as any).collaborationIds(JSON.stringify(params))))
  kitLeases(host)
  const local = {tableId:1, recordId:row.id, values:{title:'mine'}}
  const cell = await session.cell(1,row.id,field.id)
  const holder = {principalId:'peer',name:'Ada',color:'#bd4776',self:false}
  const held = scopes => broadcast({leases:scopes.map(scope => ({scope, holder}))})
  async function refused(method,params) {
    const version = b.version()
    const undo = run(b,'history.state')
    const edit = vi.fn(async () => run(b,method,params))
    await expect(session.run(method,params,edit)).rejects.toBeInstanceOf(LeaseRefused)
    expect(edit).not.toHaveBeenCalled()
    expect(b.version()).toEqual(version)
    expect(run(b,'history.state')).toEqual(undo)
    expect(notices.at(-1)).toMatchObject({title:expect.stringContaining('Ada'),color:holder.color})
  }
  try {
    held(cell)
    await refused('record.set',local)
    await refused('record.delete',local)
    await refused('field.set',{tableId:1,fieldId:field.id,title:'rename'})
    await refused('table.delete',{tableId:1})
    await refused('edit.transact',{ops:[{op:'cells.set',tableId:1,records:[{rowKey:other.rowKey,values:{title:'partial'}},{rowKey:row.rowKey,values:{title:'held'}}]}]})
    for (const [method,params] of [
      ['record.set',{...local,recordId:other.id}],
      ['record.set',{...local,values:{status:'Done'}}],
      ['record.add',{tableId:1,values:{title:'new'}}],
      ['tableView.setSorts',{tableId:1,viewId:table.views[0].id,items:[]}],
      ['edit.transact',{ops:[{op:'records.move',tableId:1,rowKeys:[other.rowKey],before:row.rowKey}]}],
    ] as const) {
      const edit = vi.fn(async () => run(b,method,params))
      await session.run(method,params,edit)
      expect(edit).toHaveBeenCalledOnce()
    }
    for (const [method,params] of [['record.delete',local],['field.delete',{tableId:1,fieldId:field.id}],['table.set',{tableId:1}]] as const) {
      held(await session.scopes(method,params))
      await refused('record.set',local)
    }
    expect(await session.scopes('record.set',{...local,values:{notes:'long text'}})).toEqual([])
  } finally { a.free(); b.free() }
})

it("takes for an agent's step the leases the person's edit takes, refusing it while another session holds one", async () => {
  const { TableCollaboration, agentLeaseScope, installTableLeases } = await import('./collaboration')
  const { kitLeases } = await import('@kition/base/editor')
  const doc = TableDocument.create('Agent.ktable', 0, 0)
  const run = (method: string, params: Record<string, unknown> = {}) => JSON.parse(doc.execute(method, JSON.stringify(params))).result
  const row = run('record.add', { tableId: 1, values: { title: 'one' } })
  const other = run('record.add', { tableId: 1, values: { title: 'two' } })
  const third = run('record.add', { tableId: 1, values: { title: 'three' } })
  const table = run('file.get').tables[0]
  const title = table.fields.find((f: { name: string }) => f.name === 'title')
  const status = table.fields.find((f: { name: string }) => f.name === 'status')
  const view = table.views[0]
  let broadcast: (params: unknown) => void = () => {}
  const acquired: string[] = []
  const released: string[] = []
  const host = {
    init: { capabilities: ['lease'], document: {} },
    notify: () => {},
    peer: {
      on: (_key: string, fn: (params: unknown) => void) => { broadcast = fn },
      request: async (method: string, params: { scope: string }) => {
        if (method === 'host/leases') return { leases: [] }
        if (method === 'host/leaseAcquire') acquired.push(params.scope)
        if (method === 'host/leaseRelease') released.push(params.scope)
        return { lease: { scope: params.scope, holder: { principalId: 'self', name: 'Self', self: true } } }
      },
    },
  } as never
  const ids = async (params: Record<string, unknown>) => JSON.parse((doc as unknown as { collaborationIds(p: string): string }).collaborationIds(JSON.stringify(params)))
  const engine = {
    invoke: async (name: string, ...args: unknown[]) => (doc as unknown as Record<string, (...a: unknown[]) => unknown>)[name]!(...args),
    commands: async () => JSON.parse(doc.commands()),
  } as never
  const person = new TableCollaboration(host, ids)
  const leases = kitLeases(host)
  const uninstall = installTableLeases(host)
  const ada = { principalId: 'peer', name: 'Ada', color: '#bd4776', self: false }
  const held = (scopes: string[]) => broadcast({ leases: scopes.map((scope) => ({ scope, holder: ada })) })
  // What the SDK's `useKitSession` does with `agentLeaseScope` around an `ai/run` step: the
  // scope's lease first, the step only when it is granted, then the lease let go.
  async function agentStep(command: string, params: Record<string, unknown>) {
    const scope = (await agentLeaseScope(command, params, engine)) || ''
    const version = doc.version()
    const undo = run('history.state')
    if (!scope) return { granted: true as const, scope }
    const outcome = await leases.acquire(scope)
    if (!outcome.granted) {
      expect(doc.version()).toEqual(version)
      expect(run('history.state')).toEqual(undo)
      return { ...outcome, scope }
    }
    try {
      run(command, params)
      return { ...outcome, scope }
    } finally {
      await leases.release(scope)
    }
  }
  const classes: Array<[string, string, Record<string, unknown>, Record<string, unknown>]> = [
    ['cell', 'record.set', { tableId: 1, recordId: row.id, values: { title: 'agent' } }, { tableId: 1, recordId: other.id, values: { title: 'agent' } }],
    ['record', 'record.delete', { tableId: 1, recordId: row.id }, { tableId: 1, recordId: third.id }],
    ['field', 'field.set', { tableId: 1, fieldId: title.id, title: 'Renamed' }, { tableId: 1, fieldId: status.id, title: status.title }],
    ['view', 'tableView.setSorts', { tableId: 1, viewId: view.id, items: [] }, { tableId: 1, viewId: view.id, items: [] }],
  ]
  try {
    for (const [kind, command, target, disjoint] of classes) {
      // The person's equivalent edit plans these leases; Ada holds them in her session.
      const personal = await person.scopes(command, target)
      expect([kind, personal.length > 0]).toEqual([kind, true])
      held(personal)
      const refused = await agentStep(command, target)
      expect([kind, refused.granted]).toEqual([kind, false])
      expect(refused).toMatchObject({ reason: 'held', holder: { name: 'Ada', color: '#bd4776' } })
      // The step asks for every lease the person's edit takes.
      const scope = refused.scope
      expect([kind, (scope.startsWith('[') ? JSON.parse(scope) : [scope]).sort()]).toEqual([kind, [...new Set(personal)].sort()])
      if (kind !== 'view') {
        const granted = await agentStep(command, disjoint)
        expect([kind, granted.granted]).toEqual([kind, true])
      }
      held([])
    }
    // A cell another session edits holds back the agent's edit of that cell, also when given
    // with string ids, and not its edit of another cell of the record.
    held(await person.cell(1, other.id, title.id))
    const before = doc.version()
    expect(await agentStep('record.set', { tableId: '1', recordId: String(other.id), values: { title: 'string ids' } })).toMatchObject({ granted: false, holder: { name: 'Ada' } })
    expect(await agentStep('edit.transact', { ops: [{ op: 'cells.set', tableId: 1, records: [{ rowKey: other.rowKey, values: { title: 'op' } }] }] })).toMatchObject({ granted: false })
    // An AI field's results are written into cells, so they wait for the cell as a person's edit does.
    expect(await agentStep('ai.apply', { tableId: 1, fieldId: title.id, results: [{ recordId: other.id, text: 'generated' }] })).toMatchObject({ granted: false, holder: { name: 'Ada' } })
    expect(doc.version()).toEqual(before)
    expect(await agentStep('record.set', { tableId: 1, recordId: other.id, values: { status: 'Done' } })).toMatchObject({ granted: true })
    // Sorting or filtering moves nothing in the data, so it waits for no cell.
    expect(await agentStep('tableView.setSorts', { tableId: 1, viewId: view.id, items: [] })).toMatchObject({ granted: true })
    held([])
    // Long text merges, as the person's typing does; reads take nothing.
    expect(await agentLeaseScope('record.set', { tableId: 1, recordId: row.id, values: { notes: 'long text' } }, engine)).toBeNull()
    for (const [command, params] of [['record.list', { tableId: 1 }], ['tableView.getSorts', { tableId: 1, viewId: view.id }], ['file.read', { tableId: 1 }]] as const) {
      expect([command, await agentLeaseScope(command, params, engine)]).toEqual([command, null])
    }
    // The same leases for a step in the published form, which is what `ai/run` gives.
    const read = JSON.parse(doc.inspect()).tables[0]
    const fieldId = (name: string) => read.fields.find((f: { name: string }) => f.name === name).id
    const recordId = (record: { rowKey: string }) => `record:${record.rowKey}`
    const scopesOf = async (command: string, params: Record<string, unknown>) => {
      const scope = await agentLeaseScope(command, params, engine)
      return scope === null ? [] : scope.startsWith('[') ? JSON.parse(scope) : [scope]
    }
    const personal = async (method: string, params: Record<string, unknown>) => [...new Set(await person.scopes(method, params))].sort()
    const published: Array<[string, Record<string, unknown>, string[]]> = [
      ['record.set', { records: [{ id: recordId(row), values: { [fieldId('title')]: 'agent' } }] }, await personal('record.set', { tableId: 1, recordId: row.id, values: { title: 'agent' } })],
      ['record.delete', { ids: [recordId(row)] }, await personal('record.delete', { tableId: 1, recordId: row.id })],
      ['field.set', { id: fieldId('title'), title: 'Renamed' }, await personal('field.set', { tableId: 1, fieldId: title.id, title: 'Renamed' })],
      ['tableView.set', { id: read.views[0].id, sorts: [] }, await personal('tableView.setSorts', { tableId: 1, viewId: view.id, items: [] })],
      ['table.set', { id: read.id, title: 'Renamed' }, await personal('table.set', { tableId: 1, title: 'Renamed' })],
    ]
    for (const [command, params, leases] of published) {
      expect([command, leases.length > 0]).toEqual([command, true])
      expect([command, await scopesOf(command, params)]).toEqual([command, leases])
    }
    expect(await scopesOf('file.import', { path: 'People.csv' })).toEqual(['*'])
    expect(await scopesOf('record.set', { records: [{ id: recordId(row), values: { [fieldId('notes')]: 'long text' } }] })).toEqual([])
    expect(await scopesOf('record.add', { table: read.id, records: [{ values: { [fieldId('title')]: 'new' } }] })).toEqual([])
    // Every lease a granted step took is let go when it ends.
    expect(acquired.length).toBeGreaterThan(0)
    expect([...released].sort()).toEqual([...acquired].sort())
  } finally {
    uninstall()
    doc.free()
  }
})
