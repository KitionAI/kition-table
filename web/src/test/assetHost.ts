import { createHash } from 'node:crypto'
import type { TableAssets } from '../assets'

/**
 * A host's asset store in memory, as the development host serves it (`asset.put`, `asset.get`):
 * bytes by their SHA-256. `puts` counts what the kit kept; without `keeps` it serves no assets.
 */
export function memoryAssetHost({ keeps = true }: { keeps?: boolean } = {}) {
  const store = new Map<string, { bytes: ArrayBuffer; mime: string }>()
  const puts: Array<{ hash: string; mime: string; name?: string }> = []
  const host = {
    hasService: (service: string) => keeps && (service === 'asset.put' || service === 'asset.get'),
    service: async (service: string, params: { bytes?: ArrayBuffer; mime?: string; name?: string; hash?: string }) => {
      if (!keeps) throw new Error(`the host serves no ${service}`)
      if (service === 'asset.put') {
        const bytes = params.bytes!
        const hash = createHash('sha256').update(new Uint8Array(bytes)).digest('hex')
        if (!store.has(hash)) store.set(hash, { bytes: bytes.slice(0), mime: params.mime ?? '' })
        puts.push({ hash, mime: params.mime ?? '', ...(params.name ? { name: params.name } : {}) })
        return { hash }
      }
      if (service === 'asset.get') {
        const found = store.get(params.hash!)
        return { asset: found ? { bytes: found.bytes.slice(0), mime: found.mime } : null }
      }
      throw new Error(`no ${service}`)
    },
  }
  const assets: TableAssets = { host: host as unknown as TableAssets['host'], unavailable: 'Files cannot be added here: this app keeps no attachments' }
  return { assets, store, puts }
}
