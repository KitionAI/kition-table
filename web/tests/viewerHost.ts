/**
 * A host for `tests/hand/viewer.mjs`, on the base's own host (`@kition/base/host`): it opens a table
 * for a person who may only view it, or edit it, with what the page lets them take out, and records
 * everything the kit asks of it, and every error of the host, while it opens and after.
 * `window.viewerHost.open` mounts the kit; `run` and `batch` do what an agent would, and answer a
 * refusal as the kit gives it.
 */
import { mountKit, type KitConnection, type KitHostHandlers } from '@kition/base/host'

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

const failed = (error: unknown) => {
  log.error.push(error instanceof Error ? error.message : String(error))
}
// What fails in the host once the table is open: no caller hears it, so it is told here.
window.addEventListener('error', (event) => failed(event.error ?? event.message))
window.addEventListener('unhandledrejection', (event) => failed(event.reason))

/** `handlers`, each of whose failures is told before the kit is given it. */
function told(handlers: KitHostHandlers): KitHostHandlers {
  const watched = Object.entries(handlers).map(([name, handler]) => {
    if (typeof handler !== 'function') return [name, handler]
    return [name, (...given: unknown[]) => {
      try {
        const answer = (handler as (...given: unknown[]) => unknown)(...given)
        if (answer instanceof Promise) answer.catch(failed)
        return answer
      } catch (error) {
        failed(error)
        throw error
      }
    }]
  })
  return Object.fromEntries(watched) as KitHostHandlers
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
        handlers: told({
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
        }),
      })
    } catch (error) {
      failed(error)
      throw error
    }
  },
  inspect: () => opened().ai.inspect(),
  /** Runs `steps` as an agent would: the refusal, or null when they ran. */
  run: (steps: Parameters<KitConnection['ai']['run']>[0], draft: boolean) => refusal(opened().ai.run(steps, false, draft ? { draft } : undefined), 'reason'),
  /** Edits the objects as an agent's script would: the refusal, or null when they were edited. */
  batch: (ops: unknown[]) => refusal(opened().model.batch({ origin: { kind: 'agent', principal: 'agent:reader', label: 'Agent' }, ops } as Parameters<KitConnection['model']['batch']>[0]), 'code'),
}

/**
 * How a call was refused. Its `code` is the word the kit's error carries in its data, under `word`
 * (`reason` for a run, `code` for a batch: what an agent's tools make their `error.code` of), and
 * null for an error without one, whatever its message says.
 */
async function refusal(run: Promise<unknown>, word: 'reason' | 'code'): Promise<{ error: { code: string | null; message: string } } | null> {
  try {
    await run
    return null
  } catch (error) {
    const code = (error as { data?: Record<string, unknown> } | null)?.data?.[word]
    return { error: { code: typeof code === 'string' ? code : null, message: error instanceof Error ? error.message : String(error) } }
  }
}

;(window as unknown as { viewerHost: typeof host }).viewerHost = host
