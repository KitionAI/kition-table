import { assetHashOf, assetRef } from '@kition/base/editor'

/**
 * Attachments are assets the host keeps (Kit UI protocol section 7k, `asset.put` and `asset.get`):
 * an attachment value's `url` is `kition-asset:<sha256>` (the lowercase hex SHA-256 of the bytes),
 * and the document never holds the bytes. On the person's machine the host keeps them in the
 * workspace's `.kition/objects/`, on Kition One in its object store; the data source reads and
 * stores them (`TableDataSource.attachments`).
 */
/**
 * The asset hash `url` names (`kition-asset:<sha256>`), or `null` when it names none. A reference
 * is stored with its hash in lower case (kition-sdk's kit-assets R1); any other spelling is none.
 */
export function assetHashOfURL(url: unknown): string | null {
  if (typeof url !== 'string') return null
  const reference = url.trim()
  const hash = assetHashOf(reference)
  return hash !== null && reference === assetRef(hash) ? hash : null
}

/** The attachment URL that names the asset `hash`. */
export function assetURL(hash: string) {
  return assetRef(hash)
}
