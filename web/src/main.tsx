import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, defineKitUi } from '@kition/base/editor'
// The editor's stylesheet first (its theme variables, Tailwind, and the `.data-*` classes), then
// @kition/base/editor's, so the shell keeps its own look over Tailwind's reset.
import './styles/index.css'
import '@kition/base/editor/styles.css'
import './app.css'
import { App } from './App'
import { CAPABILITIES } from './capabilities'
import { createTableI18n } from './i18n'
import { CATALOGS } from './strings'
import manifest from '../../kit.json'
import { DECLARED_MENUS } from './TableTabs'

/**
 * Every element this editor draws besides engine commands (Kit UI protocol section 9): its menus
 * (the File menu's own row among them; the File menu is kit-editor's `fileTab`) and the sidebar of
 * tables and dashboards.
 */
const KIT_UI = defineKitUi({
  menus: DECLARED_MENUS,
  tools: [],
  panels: [{ id: 'panel:tables', label: 'tables' }],
  tabs: [],
  groups: [],
  controls: [],
})

const root = createRoot(document.getElementById('root')!)

// Opened outside a host, the page says where it belongs instead of waiting forever.
const alone = window.setTimeout(() => {
  const t = createKitStrings(CATALOGS, navigator.language)
  root.render(<div className="kui-alone">{t('noHost')}</div>)
}, 3000)

// The manifest's `exports` give the frame its export button and dialog (KitCommon CM-F); the engine
// answers each file's bytes in `agent.export.data`.
void connectHost({
  id: manifest.id,
  version: manifest.version,
  capabilities: CAPABILITIES,
  ui: KIT_UI,
  brand: manifest.ui.brand,
  exports: manifest.exports,
  exportData: manifest.agent.export.data,
  // agent.editorOnly: the editor refuses an agent's step a parameter the kit keeps for a person.
  agent: manifest.agent,
}).then(async (host) => {
  window.clearTimeout(alone)
  const i18n = await createTableI18n(host.init.locale)
  // No StrictMode: its doubled effects would open the document twice, in two engine workers.
  root.render(<App host={host} i18n={i18n} />)
})
