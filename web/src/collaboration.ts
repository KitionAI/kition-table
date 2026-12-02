import { kitLeases, withObjectLease, type HostConnection } from '@kition/sdk/editor'

type Params = Record<string, unknown>
export type LocalPlace = { record?: number; field?: number; table?: number; view?: number; document?: boolean; dashboard?: string; widget?: string }
export type Ids = {
  table: string | null
  fields: [number, string, string, string][]
  records: [number, string][]
  views: [number, string][]
  objects: [string, LocalPlace][]
}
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
    return field[3] === 'long_text' ? [] : cellScopes(ids.table, record, field[1])
  }

  async scopes(method: string, p: Params): Promise<string[]> {
    if (method === 'edit.transact') {
      const plans = await Promise.all((p.ops as Params[]).map(op => this.scopes(String(op.op), op)))
      return plans.flat()
    }
    if (method === 'dashboard.set' || method === 'dashboard.delete') return [container('dashboard:' + p.dashboardId)]
    if (method === 'file.runImport' || method === 'file.import') return ['*']
    if (p.tableId == null || ['record.add','records.create','record.bulkCopy','file.importCsv','attachment.add'].includes(method)) return []
    const ids = await this.ids({ tableId:p.tableId, recordIds:p.recordId == null ? (p.ids ?? []) : [p.recordId], viewIds:p.viewId == null ? [] : [p.viewId] })
    const table = ids.table
    if (!table) throw new Error('This table has been removed.')
    const records = new Map(ids.records)
    const field = ids.fields.find(([id]) => id === (p.fieldId ?? p.field_id))
    const row = records.get(Number(p.recordId))
    if (method === 'record.delete' && row) return definition(table,row)
    if (method === 'records.delete' || method === 'record.bulkDelete') return ((p.rowKeys ?? p.row_keys) as string[]).flatMap(id => definition(table,id))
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
    const assignments = (record: string, values: unknown) => {
      const keys = new Set(Object.keys((values ?? {}) as Params))
      return ids.fields.filter(([, , name, type]) => keys.has(name) && type !== 'long_text').flatMap(([,key]) => cellScopes(table,record,key))
    }
    if (method === 'record.set' && row) return [...assignments(row,p.values), ...(p.order == null ? [] : [object(table,'record-order:' + table)])]
    if (method === 'cells.set') return (p.records as {rowKey:string; values:Params}[]).flatMap(r => assignments(r.rowKey,r.values))
    if (method === 'grid.clear') return ids.records.flatMap(([,record]) => assignments(record,p.values))
    return []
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
