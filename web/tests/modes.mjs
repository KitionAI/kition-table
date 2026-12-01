// The editor in each display mode (@kition/sdk/editor's EditorFrame), through the development host:
// node tests/modes.mjs [chromium|webkit]. The editor has no frame tabs (its File menu is in the top
// bar's actions), so Menus and Classic draw the same, as Menus, and there is no mode button.
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { runModeSmoke } from '@kition/sdk/dev-host/mode-smoke'

await runModeSmoke({
  kit: 'kit.table',
  config: new URL('../vite.config.ts', import.meta.url).pathname,
  browser: process.argv[2] === 'webkit' ? webkit : chromium,
  createServer,
})
