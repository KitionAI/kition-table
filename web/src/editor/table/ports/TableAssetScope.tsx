import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { assetHashOfURL } from '../lib/assetAttachments'
import { useTableDataSource, type TableDataSource } from './TableDataSource'
import { resolveTableFileURL, TableHostProvider, useTableHost, type TableHost } from './TableHost'

type AssetURL = { state: 'loading' } | { state: 'ready'; url: string } | { state: 'failed' }

/**
 * Object URLs of the attachments one document shows, made from the bytes the data source reads
 * (`attachments.read`, the host's asset store): loaded on first use, kept while the document is
 * open, revoked after.
 */
class AssetURLCache {
  private readonly entries = new Map<string, AssetURL>()
  private disposed = false

  constructor(
    private readonly read: NonNullable<TableDataSource['attachments']>['read'],
    private readonly documentId: number,
    private readonly onLoaded: () => void,
  ) {}

  /** The asset's URL, or `''` while it loads (it starts loading now) or when it cannot be read. */
  url(hash: string): string {
    const entry = this.entries.get(hash)
    if (entry) return entry.state === 'ready' ? entry.url : ''
    this.entries.set(hash, { state: 'loading' })
    void this.load(hash)
    return ''
  }

  private async load(hash: string) {
    try {
      const asset = await this.read({ documentId: this.documentId, hash })
      if (this.disposed) return
      const bytes = asset.data.slice()
      const type = asset.mimeType || 'application/octet-stream'
      const url = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type }))
      this.entries.set(hash, { state: 'ready', url })
      this.onLoaded()
    } catch {
      if (!this.disposed) this.entries.set(hash, { state: 'failed' })
    }
  }

  dispose() {
    this.disposed = true
    for (const entry of this.entries.values()) if (entry.state === 'ready') URL.revokeObjectURL(entry.url)
    this.entries.clear()
  }
}

const TableAssetDocumentContext = createContext<((documentId: number | null) => void) | null>(null)

/**
 * The document whose attachments `TableAssetScope` resolves: the editor reports the document it
 * shows, once it knows it.
 */
export function useTableAssetDocument(documentId: number | null) {
  const setDocumentId = useContext(TableAssetDocumentContext)
  useEffect(() => {
    setDocumentId?.(documentId)
  }, [documentId, setDocumentId])
}

/**
 * Gives everything inside it a host (`useTableHost`) that also handles attachments, assets the
 * host keeps (`kition-asset:<sha256>` URLs). It is the one place the editor turns such a
 * reference into a URL the page loads: every view of attachments (cells, previews, cards, the
 * record drawer, dashboards) asks `resolveFileURL`, and the grid and gallery covers read the bytes
 * through the same `attachments.read`.
 *
 * - `resolveFileURL` resolves an asset URL with an object URL made from the bytes the data
 *   source's `attachments.read` answers; other URLs go to the app's `resolveFileURL` as before.
 * - `uploadAttachment` is the app's, or else the data source's `attachments.put`.
 *
 * The host changes when an asset finishes loading, so what shows it draws again.
 */
export function TableAssetScope({ children }: { children: ReactNode }) {
  const host = useTableHost()
  const dataSource = useTableDataSource()
  const [documentId, setDocumentId] = useState<number | null>(null)
  const [loaded, setLoaded] = useState(0)
  const read = dataSource.attachments?.read

  const cache = useMemo(() => {
    if (documentId == null || !read) return null
    let scheduled = false
    return new AssetURLCache(read, documentId, () => {
      if (scheduled) return
      scheduled = true
      queueMicrotask(() => {
        scheduled = false
        setLoaded((count) => count + 1)
      })
    })
  }, [documentId, read])

  useEffect(() => () => cache?.dispose(), [cache])

  const scoped = useMemo<TableHost>(() => {
    const put = dataSource.attachments?.put
    return {
      ...host,
      resolveFileURL: (url) => {
        const hash = assetHashOfURL(url)
        if (!hash) return resolveTableFileURL(host, url)
        return cache ? cache.url(hash) : ''
      },
      uploadAttachment: host.uploadAttachment ?? (put ? (params) => put(params) : undefined),
    }
    // `loaded` is a dependency on purpose: a new host makes what shows assets draw again.
  }, [host, dataSource, cache, loaded])

  return (
    <TableAssetDocumentContext.Provider value={setDocumentId}>
      <TableHostProvider value={scoped}>{children}</TableHostProvider>
    </TableAssetDocumentContext.Provider>
  )
}
