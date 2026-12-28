import { colourOf, kitLeases, withObjectLease, type HostConnection, type KitEngine, type LeaseOutcome } from '@kition/base/editor'

type Params = Record<string, unknown>
export type LocalPlace = { record?: number; field?: number; table?: number; view?: number; document?: boolean; dashboard?: string; widget?: string }
export type Ids = {
  table: string | null
  fields: [number, string, string, string][]
  records: [number, string][]
  views: [number, string][]
  objects: [string, LocalPlace][]
}
type IdsOf = (params: Params) => Promise<Ids>
type Scope = { type: 'page'; page: string } | { type: 'object'; page: string; id: string }
const container = (page: string) => JSON.stringify({ type: 'page', page })
const object = (page: string, id: string) => JSON.stringify({ type: 'object', page, id })
export const cellObject = (table: string, record: string, field: string) => object(table, ['cell', record, field].join(':'))

export function scopeOf(key: string): Scope | null {
  if (!key.startsWith('{')) return null
  try {
    const value = JSON.parse(key)
    if (typeof value.page === 'string' && (value.type === 'page' || (value.type === 'object' && typeof value.id === 'string'))) return value
  } catch { /* Another kit's scope. */ }
  return null
}

function intersects(a: string, b: string) {
  if (a === '*' || b === '*' || a === b) return true
  const x = scopeOf(a)
  const y = scopeOf(b)
  if (!x || !y) return false
  if (x.type === 'object' && y.type === 'object') return x.id === y.id
  return x.page === y.page
}

function cellScopes(table: string, record: string, field: string) {
  // A cell belongs to three containers. Each membership has its own object id,
  // so two cells in the same record or field can be held independently.
  const pair = record + ':' + field
  return [cellObject(table, record, field), object(record, 'record-cell:' + pair), object(field, 'field-cell:' + pair)]
}

function definition(table: string, id: string) {
  return [container(id), object(table, id)]
}

/** A numeric id an agent may give as a decimal string, as the engine reads it. */
const number = (value: unknown) => (typeof value === 'string' && /^\d+$/.test(value) ? Number(value) : value)
const numbers = (values: unknown) => (Array.isArray(values) ? values.map(number) : [])

/**
 * The leases an edit takes, by the command that makes it and its params: the person's editor and
 * an agent's step plan them here alike. Reads are not asked.
 */
export async function editScopes(idsOf: IdsOf, method: string, given: Params): Promise<string[]> {
  if (method === 'edit.transact') {
    const plans = await Promise.all(((given.ops ?? []) as Params[]).map(op => editScopes(idsOf, String(op.op), op)))
    return plans.flat()
  }
  if (method === 'dashboard.set' || method === 'dashboard.delete') return [container('dashboard:' + given.dashboardId)]
  if (method === 'file.runImport' || method === 'file.import') return ['*']
  const p: Params = { ...given }
  for (const key of ['tableId', 'recordId', 'fieldId', 'viewId']) if (key in p) p[key] = number(p[key])
  if (p.tableId == null || ['record.add','records.create','record.bulkCopy','file.importCsv','attachment.add'].includes(method)) return []
  const results = method === 'ai.apply' && Array.isArray(p.results) ? (p.results as Params[]).map(result => number(result.recordId)) : []
  const recordIds = p.recordId == null ? [...numbers(p.ids), ...results] : [p.recordId, ...results]
  const ids = await idsOf({ tableId:p.tableId, recordIds, viewIds:p.viewId == null ? [] : [p.viewId] })
  const table = ids.table
  if (!table) throw new Error('This table has been removed.')
  const records = new Map(ids.records)
  const field = ids.fields.find(([id]) => id === p.fieldId)
  const row = records.get(Number(p.recordId))
  if (method === 'record.delete' && row) return definition(table,row)
  if (method === 'records.delete' || method === 'record.bulkDelete') return ((p.rowKeys ?? []) as string[]).flatMap(id => definition(table,id))
  if (method === 'records.move') return [object(table,'record-order:' + table)]
  if (method === 'fields.move' || method === 'field.add' || method === 'field.duplicate') return [object(table,'field-order:' + table)]
  if (method.startsWith('field.') && field) {
    const scopes = definition(table,field[1])
    if (p.order != null) scopes.push(object(table,'field-order:' + table))
    return scopes
  }
  if (method.startsWith('tableView.')) {
    const view = new Map(ids.views).get(Number(p.viewId))
    return [object(table,view ?? 'views:' + table)]
  }
  if (method.startsWith('table.')) return [container(table)]
  if (method.startsWith('recordLink.') && row && field) return cellScopes(table,row,field[1])
  // An AI field's results are written into its cells, one per record, as the person's cell edits.
  if (method === 'ai.apply') {
    if (!field || field[3] === 'longText') return []
    const written = p.recordId == null ? results : [p.recordId]
    return written.flatMap(id => {
      const record = records.get(Number(id))
      return record ? cellScopes(table,record,field[1]) : []
    })
  }
  const assignments = (record: string, values: unknown) => {
    const keys = new Set(Object.keys((values ?? {}) as Params))
    return ids.fields.filter(([, , name, type]) => keys.has(name) && type !== 'longText').flatMap(([,key]) => cellScopes(table,record,key))
  }
  if (method === 'record.set' && row) return [...assignments(row,p.values), ...(p.order == null ? [] : [object(table,'record-order:' + table)])]
  if (method === 'cells.set') return ((p.records ?? []) as {rowKey:string; values:Params}[]).flatMap(r => assignments(r.rowKey,r.values))
  if (method === 'grid.clear') return ids.records.flatMap(([,record]) => assignments(record,p.values))
  return []
}

/** Several scopes travel as one JSON array: the SDK's `agentLeaseScope` answers one scope. */
const parts = (scope: string): string[] => (scope.startsWith('[') ? JSON.parse(scope) : [scope])

/** The commands that edit the document, by engine (its `commands()`, which do not change). */
const writes = new WeakMap<KitEngine, Promise<Set<string>>>()
function editing(engine: KitEngine) {
  let known = writes.get(engine)
  if (!known) {
    known = engine.commands().then(list => new Set(list.filter(command => command.mutates).map(command => command.id)))
    known.catch(() => writes.delete(engine))
    writes.set(engine, known)
  }
  return known
}

/**
 * The lease an agent's `ai/run` step takes (`useKitSession`'s `agentLeaseScope`): the same leases
 * the person's equivalent edit takes, as one JSON array when there are several. A read takes none;
 * nor does an edit that merges (long text) or makes something new. The agent's step comes in the
 * published form (`record.set {records: [{id, values}]}`): the engine names the requests it makes,
 * which are the person's (`agentCalls`; null for a host's step, in the editor's form already).
 */
export async function agentLeaseScope(command: string, params: Params, engine: KitEngine): Promise<string | null> {
  if (!(await editing(engine)).has(command)) return null
  const ids: IdsOf = async query => JSON.parse(await engine.invoke<string>('collaborationIds', JSON.stringify(query)))
  const planned = JSON.parse(await engine.invoke<string>('agentCalls', command, JSON.stringify(params))) as [string, Params][] | null
  const plans = await Promise.all((planned ?? [[command, params] as [string, Params]]).map(([method, body]) => editScopes(ids, method, body)))
  const scopes = [...new Set(plans.flat())].sort()
  return scopes.length > 1 ? JSON.stringify(scopes) : (scopes[0] ?? null)
}

/**
 * The SDK's lease store asks the host for one scope at a time and compares scopes as strings. An
 * agent step's array asks for each of its scopes, each checked against the others' leases with
 * the rule a hierarchical host applies (a container and what is in it, two objects by id), and
 * gives back the ones it got when one is refused. Grants are counted, so a step on what this
 * session's own edit holds keeps that edit's lease. Answers how to undo it.
 */
export function installTableLeases(host: HostConnection) {
  const store = kitLeases(host)
  const { acquire, release } = store
  const held = new Map<string, { count: number; grant: Extract<LeaseOutcome, { granted: true }> }>()
  let tail: Promise<unknown> = Promise.resolve()
  const order = <T,>(work: () => Promise<T>) => {
    const step = tail.then(work)
    tail = step.then(() => {}, () => {})
    return step
  }
  const drop = async (keys: string[]) => {
    for (const key of keys) {
      const item = held.get(key)
      if (item && --item.count === 0) {
        held.delete(key)
        await release(key)
      }
    }
  }
  store.acquire = (scope, options) => order(async () => {
    if (!scope) return acquire(scope, options)
    const granted: string[] = []
    let result: LeaseOutcome = { granted: true, lease: null }
    try {
      for (const key of parts(scope)) {
        const other = store.list().find(lease => !lease.holder.self && intersects(key, lease.scope))
        const mine = held.get(key)
        result = other ? { granted: false, reason: 'held', holder: other.holder } : (mine?.grant ?? await acquire(key, options))
        if (!result.granted) {
          await drop(granted)
          return result
        }
        if (mine) mine.count++
        else held.set(key, { count: 1, grant: result })
        granted.push(key)
      }
      return result
    } catch (error) {
      await drop(granted)
      throw error
    }
  })
  store.release = scope => order(() => drop(parts(scope)))
  return () => {
    store.acquire = acquire
    store.release = release
    void order(() => Promise.all([...held.keys()].map(key => release(key))))
  }
}

function deferred<T>() {
  let resolve: (value: T) => void
  let reject: (reason: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

export class TableCollaboration {
  constructor(readonly host: HostConnection, readonly ids: (params: Params) => Promise<Ids>) {}
  get coordinated() { return this.host.init.capabilities.includes('lease') }

  async cell(tableId: number, recordId: number, fieldId: number): Promise<string[]> {
    const ids = await this.ids({ tableId, recordIds: [recordId] })
    const record = new Map(ids.records).get(recordId)
    const field = ids.fields.find(([id]) => id === fieldId)
    if (!record || !field || !ids.table) throw new Error('This cell has been removed.')
    return field[3] === 'longText' ? [] : cellScopes(ids.table, record, field[1])
  }

  scopes(method: string, p: Params): Promise<string[]> {
    return editScopes(this.ids, method, p)
  }

  // Keep a gesture and its commit under the same grant. Multiple overlapping
  // operations on this tab release the host lease after the last user finishes.
  private readonly grants = new Map<string, { ready: Promise<boolean>; users: number; end: () => void; done: Promise<unknown> }>()

  private async acquire(key: string): Promise<() => Promise<void>> {
    let grant = this.grants.get(key)
    if (grant?.users === 0) {
      await grant.done
      return this.acquire(key)
    }
    // A grant taken earlier (a cell editor's, from entry to commit) may have expired while the
    // connection was down and someone else may hold it now: confirm it before writing (L2).
    if (grant && this.coordinated && (await grant.ready.catch(() => false))) {
      const still = await kitLeases(this.host).reconfirm(key)
      if (!still.granted) {
        const refused = still as Extract<LeaseOutcome, { granted: false }>
        if (refused.reason === 'held' && refused.holder) {
          const { name, principalId, color } = refused.holder
          // Match the SDK's initial lease refusal when a previous grant has expired.
          this.host.notify({
            level: 'info',
            title: `${name} is editing this cell`,
            ...(color || this.host.init.capabilities.includes('notice-color') ? { color: colourOf(principalId, color) } : {}),
          })
        } else {
          this.host.notify({ level: 'warning', title: 'The other editors cannot be reached: this cell was not changed' })
        }
        throw new LeaseRefused()
      }
    }
    if (!grant) {
      const ready = deferred<boolean>()
      const hold = deferred<void>()
      const held = kitLeases(this.host).list().find(l => !l.holder.self && intersects(l.scope,key))
      const done = withObjectLease(this.host, held?.scope ?? key, async () => {
        // In a host with hierarchical locks the server checks the same
        // intersection atomically. The dev host only compares strings.
        if (held) return
        ready.resolve(true)
        await hold.promise
      }).then(() => ready.resolve(false), e => ready.reject(e))
      grant = { ready:ready.promise, users:0, end:hold.resolve, done }
      this.grants.set(key,grant)
    }
    grant.users++
    const release = async () => {
      if (--grant.users === 0) {
        grant.end()
        await grant.done
        if (this.grants.get(key) === grant) this.grants.delete(key)
      }
    }
    try {
      if (!await grant.ready) throw new LeaseRefused()
      return release
    } catch (error) {
      await release()
      throw error
    }
  }

  async withScopes<T>(scopes: string[], edit: () => Promise<T>): Promise<T> {
    const releases = []
    try {
      for (const key of [...new Set(scopes)].sort()) releases.push(await this.acquire(key))
      return await edit()
    } finally {
      for (const release of releases.reverse()) await release()
    }
  }

  async run<T>(method: string, params: Params, edit: () => Promise<T>) {
    return this.coordinated ? this.withScopes(await this.scopes(method, params), edit) : edit()
  }
}

export class LeaseRefused extends Error {}
