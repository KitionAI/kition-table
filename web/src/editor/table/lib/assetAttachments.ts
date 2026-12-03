/**
 * Attachments are assets the host keeps (Kit UI protocol section 7k, `asset.put` and `asset.get`):
 * an attachment value's `url` is `kition-asset:<sha256>` (the lowercase hex SHA-256 of the bytes),
 * and the document never holds the bytes. On the person's machine the host keeps them in the
 * workspace's `.kition/objects/`, on Kition One in its object store; the data source reads and
 * stores them (`TableDataSource.attachments`).
 */
const ASSET_URL_SCHEME = 'kition-asset:'

const ASSET_URL = /^kition-asset:([0-9a-f]{64})$/

/** The asset hash `url` names (`kition-asset:<sha256>`), or `null` when it names none. */
export function assetHashOfURL(url: unknown): string | null {
  if (typeof url !== 'string') return null
  return ASSET_URL.exec(url.trim())?.[1] ?? null
}

/** The attachment URL that names the asset `hash`. */
export function assetURL(hash: string) {
  return `${ASSET_URL_SCHEME}${hash}`
}
