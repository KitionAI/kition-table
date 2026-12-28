import type { Catalog } from '@kition/base/editor'

/**
 * The strings the shell hands @kition/base/editor (`createKitStrings`), which also hands them to
 * Tessera's components (the frame's StringsProvider, with no locale of its own): the shell's own
 * (`en-US`), and in every locale the editor ships, the texts Tessera's components draw by key
 * (`locales/<locale>/tessera.json`: a close button's name, a menu's search, "No data", …). Without
 * them a Tessera component would draw its English in every locale. The editor's own strings are
 * i18next's, in `locales/<locale>/{table,common}.json`.
 */
const TESSERA = import.meta.glob<Catalog>('../locales/*/tessera.json', { eager: true, import: 'default' })

const enUS: Catalog = {
  openFailed: 'The table could not be opened',
}

const tessera = Object.fromEntries(
  Object.entries(TESSERA).map(([file, catalog]) => [file.split('/').at(-2) ?? '', catalog]),
)

export const CATALOGS: Record<string, Catalog> = {
  ...tessera,
  'en-US': { ...tessera['en-US'], ...enUS },
}
