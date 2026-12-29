/**
 * A host for `tests/hand/viewer.mjs`, on the base's own host (`@kition/base/host`): it opens a table
 * for a person who may only view it, or edit it, with what the page lets them take out, and records
 * everything the kit asks of it. `window.viewerHost.open` mounts the kit; `agent` runs what an agent
 * would, and answers the reason of a refusal.
 */
import { mountKit, type KitConnection } from '@kition/base/host'

type Reading = { mode: 'view' | 'edit'; download: boolean; file: string }

const NAME = 'Viewer.ktable'
const log = {
  writes: [] as string[],
  creates: [] as string[],
  changed: [] as Array<{ dirty: boolean; revision: number }>,
  saved: [] as string[],
  notify: [] as unknown[],
  error: [] as string[],
}

/** What a page that shows documents gives its frame: no downloads for a person who may not take the file. */
function frameFor(download: boolean) {
  const frame = document.createElement('iframe')
  frame.title = 'Table'
  frame.setAttribute('sandbox', `allow-scripts allow-same-origin allow-forms ${download ? 'allow-downloads ' : ''}allow-popups`)
  frame.setAttribute('allow', 'clipboard-read; clipboard-write; fullscreen')
  frame.src = `../index.html?${Date.now()}`
  document.body.append(frame)
  return frame
}

let connection: KitConnection | null = null
const opened = () => {
  if (!connection) throw new Error('no table is open')
  return connection
}

const host = {
  log,
  async open({ mode, download, file }: Reading) {
    const bytes = Uint8Array.from(atob(file), (c) => c.charCodeAt(0))
    let version = '1'
    try {
      connection = await mountKit(frameFor(download), {
        origin: location.origin,
        host: { name: 'Viewer test host', version: '1' },
        document: {
          path: NAME,
          name: NAME,
          bytes: bytes.slice().buffer,
          version,
          ...(mode === 'view' ? { readOnly: true } : {}),
          permissions: { download, export: true, share: true },
        },
        theme: { colorScheme: 'light', tokens: {} },
        locale: 'en-US',
        shortcuts: [],
        ui: { hide: ['tab:*'] },
        handlers: {
          read: () => ({ bytes: bytes.slice().buffer, version, size: bytes.byteLength }),
          stamp: () => ({ version }),
          write: ({ path, mode: kind }) => {
            ;(kind === 'export' ? log.creates : log.writes).push(path)
            version = String(Number(version) + 1)
            log.saved.push(version)
            return { path, version }
          },
          changed: ({ dirty, revision }) => {
            log.changed.push({ dirty, revision })
          },
          notify: (notice) => {
            log.notify.push(notice)
          },
        },
      })
    } catch (error) {
      log.error.push(error instanceof Error ? error.message : String(error))
      throw error
    }
  },
  inspect: () => opened().ai.inspect(),
  /** Runs `steps` as an agent would; the reason it was refused for, or null when it ran. */
  run: (steps: Parameters<KitConnection['ai']['run']>[0], draft: boolean) => refusal(opened().ai.run(steps, false, draft ? { draft } : undefined)),
  /** Edits the objects as an agent's script would; the reason it was refused for, or null when it did. */
  batch: (ops: unknown[]) => refusal(opened().model.batch({ origin: { kind: 'agent', principal: 'agent:reader', label: 'Agent' }, ops } as Parameters<KitConnection['model']['batch']>[0])),
}

async function refusal(run: Promise<unknown>): Promise<string | null> {
  try {
    await run
    return null
  } catch (error) {
    const data = (error as { data?: { code?: string; reason?: string } }).data
    return data?.code ?? data?.reason ?? (error instanceof Error ? error.message : String(error))
  }
}

;(window as unknown as { viewerHost: typeof host }).viewerHost = host
