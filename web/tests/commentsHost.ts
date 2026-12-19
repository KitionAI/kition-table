/**
 * A host for `tests/comments-by-hand.mjs`: it opens a table as an editor, a person who may only
 * comment, or a person who may only view, and keeps the document's KDM state beside the file
 * (capability `kdm-state`) and the bytes a save writes, so a later page opens what an earlier one
 * saved. Comments are the document's own: the host keeps no threads of its own.
 *
 * `?role=editor|commenter|viewer`; `?me=<id>&name=<name>` gives the person the host's identity
 * (`document.comments`). `window.commentHostSeed` (set before the page loads) is the file to open,
 * with the KDM state an earlier page saved (`commentHost.saved()`).
 */
import { mountKit, type KitConnection } from '@kition/sdk/host'

type Seed = { file: string; version: string; snapshot?: string; blobs?: string; fileStamp?: string }

const query = new URLSearchParams(location.search)
const role = query.get('role') ?? 'editor'
const me = query.get('me') ?? `user:${role}`
const name = query.get('name') ?? role
const status = document.getElementById('status') as HTMLElement
const frame = document.getElementById('kit') as HTMLIFrameElement
const seed = (window as unknown as { commentHostSeed?: Seed }).commentHostSeed

const encode = (bytes: ArrayBuffer) => {
  let text = ''
  for (const byte of new Uint8Array(bytes)) text += String.fromCharCode(byte)
  return btoa(text)
}
const decode = (text: string) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0)).buffer

let connection: KitConnection | null = null
let file = seed ? decode(seed.file) : await (await fetch('../sample/Sample.ktable')).arrayBuffer()
let version = seed?.version ?? '1'
// A KDM state without attachments has empty blobs, which encode as '': that is still a KDM state.
let kdmState: { snapshot: ArrayBuffer; blobs: ArrayBuffer; fileStamp: string } | null =
  seed?.snapshot && seed.blobs != null ? { snapshot: decode(seed.snapshot), blobs: decode(seed.blobs), fileStamp: seed.fileStamp ?? seed.version } : null

const host = {
  connection: () => connection,
  /** The file and its KDM state, for another page to open (`commentHostSeed`). */
  saved: (): Seed => ({ file: encode(file), version, ...(kdmState ? { snapshot: encode(kdmState.snapshot), blobs: encode(kdmState.blobs), fileStamp: kdmState.fileStamp } : {}) }),
}
;(window as unknown as { commentHost: typeof host }).commentHost = host

const readOnly = role === 'viewer' || role === 'commenter'
frame.src = `../index.html?${Date.now()}`
connection = await mountKit(frame, {
  origin: location.origin,
  host: { name: 'Comment test host', version: '1' },
  document: {
    path: 'Launch.ktable',
    name: 'Launch.ktable',
    bytes: file.slice(0),
    version,
    ...(readOnly ? { readOnly: true } : {}),
    comments: { me, name, canComment: role !== 'viewer', othersReadOnly: true },
  },
  theme: { colorScheme: 'light', tokens: {} },
  locale: 'en-US',
  shortcuts: [],
  ui: { modes: { allowed: ['classic'], default: 'classic' } },
  handlers: {
    read: () => ({ bytes: file.slice(0), version, size: file.byteLength }),
    stamp: () => ({ version }),
    write: ({ path, bytes }) => {
      file = bytes
      version = String(Number(version) + 1)
      return { path, version }
    },
    kdmStateRead: () => kdmState,
    kdmStateWrite: ({ snapshot, blobs, fileStamp }) => {
      kdmState = { snapshot, blobs, fileStamp }
    },
    changed: () => {},
  },
})
status.textContent = 'open'
