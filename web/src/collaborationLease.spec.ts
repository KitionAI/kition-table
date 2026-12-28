// A cell's lease is taken when its editor opens and reused when the edit commits. Before that
// commit the lease is confirmed (L2, owner 2026-12-03): if it expired while the connection was down
// and another person holds it now, the commit is refused and the person is told, instead of the
// value overwriting theirs unseen.
import { describe, expect, it, vi } from 'vitest'
import type { HostConnection } from '@kition/base/editor'
import { LeaseRefused, TableCollaboration } from './collaboration'

function fakeHost() {
  const listeners = new Map<string, (params: unknown) => void>()
  let leases: unknown[] = []
  const notify = vi.fn()
  const host = {
    init: { capabilities: ['lease'], document: { path: 'a.ktable' } },
    readOnly: false,
    notify,
    peer: {
      on: (method: string, listener: (params: unknown) => void) => listeners.set(method, listener),
      request: vi.fn(async (method: string, params: { scope?: string }) => {
        if (method === 'host/leases') return { leases }
        if (method === 'host/leaseAcquire') {
          const lease = { scope: params.scope, holder: { principalId: 'me', name: 'Me', self: true } }
          leases = [...leases, lease]
          return { lease }
        }
        return {}
      }),
    },
  }
  const change = (next: unknown[]) => {
    leases = next
    listeners.get('lease/changed')?.({ leases: next })
  }
  return { host: host as unknown as HostConnection, notify, change }
}

describe('a cell lease reused at commit', () => {
  it('commits while the lease is still this session\'s', async () => {
    const { host } = fakeHost()
    const collab = new TableCollaboration(host, async () => ({}) as never)
    const acquire = (collab as unknown as { acquire: (key: string) => Promise<() => Promise<void>> }).acquire.bind(collab)
    const open = await acquire('cell-1')
    const commit = await acquire('cell-1')
    await commit()
    await open()
  })

  it('refuses the commit and names the holder when another person holds the lease now', async () => {
    const { host, notify, change } = fakeHost()
    const collab = new TableCollaboration(host, async () => ({}) as never)
    const acquire = (collab as unknown as { acquire: (key: string) => Promise<() => Promise<void>> }).acquire.bind(collab)
    const open = await acquire('cell-1')
    // The connection dropped, the lease expired, and Ann took the cell.
    change([{ scope: 'cell-1', holder: { principalId: 'ann', name: 'Ann', self: false } }])
    await expect(acquire('cell-1')).rejects.toBeInstanceOf(LeaseRefused)
    expect(notify).toHaveBeenCalledWith({ level: 'info', title: 'Ann is editing this cell' })
    await open()
  })

  it('keeps the new holder’s assigned color on the refusal at commit', async () => {
    const { host, notify, change } = fakeHost()
    const collab = new TableCollaboration(host, async () => ({}) as never)
    const acquire = (collab as unknown as { acquire: (key: string) => Promise<() => Promise<void>> }).acquire.bind(collab)
    const open = await acquire('cell-1')
    change([{ scope: 'cell-1', holder: { principalId: 'ada', name: 'Ada', self: false, color: '#bd4776' } }])
    await expect(acquire('cell-1')).rejects.toBeInstanceOf(LeaseRefused)
    expect(notify).toHaveBeenCalledWith({ level: 'info', title: 'Ada is editing this cell', color: '#bd4776' })
    await open()
  })
})
