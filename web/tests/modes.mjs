// The editor in each display mode (@kition/base/editor's EditorFrame), through the development host:
// node tests/modes.mjs [chromium|webkit]. File is the only frame tab, so the frame shows Menus
// with no command area or mode button.
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { runModeSmoke } from '@kition/base/dev-host/mode-smoke'

await runModeSmoke({
  kit: 'kit.table',
  config: new URL('../vite.config.ts', import.meta.url).pathname,
  browser: process.argv[2] === 'webkit' ? webkit : chromium,
  createServer,
})
