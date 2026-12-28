import { assetHashOf, assetRef, getAsset, hostKeepsAssets, putAsset, type HostConnection } from '@kition/base/editor'
import type { DataAttachment } from './editor'

/**
 * The table's attachments in the host's asset store (Kit UI protocol section 7k, `asset.put` and
 * `asset.get`): an attachment value names its bytes as `kition-asset:<sha256>` and the document
 * never holds them. On the person's machine the host keeps them in the workspace's
 * `.kition/objects/`, on Kition One in its object store. A host without these services cannot take
 * an attachment: adding one is refused with `unavailable`, the person's notice.
 */
export type TableAssets = {
  host: Pick<HostConnection, 'hasService' | 'service'>
  /** The notice an attachment added in a host that keeps no assets is refused with. */
  unavailable: string
}

/** The notice without the person's strings. */
export const UNAVAILABLE = 'This app keeps no attachments'

/** An attachment refused because the host keeps no assets; its message is the person's notice. */
export class AttachmentsUnavailableError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'AttachmentsUnavailableError'
  }
}

/** Whether attachments can be added: the host keeps assets. */
export function keepsAttachments(assets: TableAssets | undefined) {
  return assets != null && hostKeepsAssets(assets.host)
}

/**
 * Keeps a file's bytes in the host's store and answers the attachment value an attachment cell
 * holds for it: `{ url: 'kition-asset:<sha256>', name, mimeType, sizeBytes, sha256 }`. Refuses
 * empty bytes, and every file when the host keeps no assets.
 */
export async function keepAttachment(
  assets: TableAssets | undefined,
  { name, mimeType, bytes }: { name: string; mimeType: string; bytes: Uint8Array | ArrayBuffer },
): Promise<DataAttachment> {
  if (!assets || !keepsAttachments(assets)) throw new AttachmentsUnavailableError(assets?.unavailable ?? UNAVAILABLE)
  if (bytes.byteLength === 0) throw new Error('Attachment content is empty')
  const mime = mimeType.trim() || 'application/octet-stream'
  const named = name.trim() || 'attachment'
  const ref = await putAsset(assets.host, bytes, mime, named)
  const hash = ref ? assetHashOf(ref) : null
  if (!ref || !hash) throw new AttachmentsUnavailableError(assets.unavailable)
  return { url: ref, name: named, mimeType: mime, sizeBytes: bytes.byteLength, sha256: hash }
}

/** The bytes of the asset `hash` from the host's store; refuses one the store does not have. */
export async function readAttachment(assets: TableAssets | undefined, hash: string): Promise<{ data: Uint8Array; mimeType: string; name: string }> {
  const asset = assets ? await getAsset(assets.host, assetRef(hash)) : null
  if (!asset) throw new Error('Attachment does not exist')
  return { data: new Uint8Array(asset.bytes), mimeType: asset.mime, name: '' }
}
