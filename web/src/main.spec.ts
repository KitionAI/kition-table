// What the page tells `connectHost` of the kit (`main.tsx`): the editor refuses an agent's step a
// parameter the kit keeps for a person only when it is given the manifest's `agent`
// (regressions/issue-agent-person-undo).
import { expect, it, vi } from 'vitest'
import manifest from '../../kit.json'

const { connectHost } = vi.hoisted(() => ({ connectHost: vi.fn((_kit: { id: string; agent?: unknown }) => new Promise<never>(() => {})) }))
vi.mock('@kition/base/editor', async (original) => ({ ...(await original<Record<string, unknown>>()), connectHost }))
vi.mock('./App', () => ({ App: () => null }))

it("gives the editor the manifest's agent face, with what the kit keeps for a person", async () => {
  document.body.innerHTML = '<div id="root"></div>'
  await import('./main')
  expect(connectHost).toHaveBeenCalledTimes(1)
  const [kit] = connectHost.mock.calls[0]
  expect(kit.id).toBe(manifest.id)
  expect(kit.agent).toEqual(manifest.agent)
})
