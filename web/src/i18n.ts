import { createInstance, type i18n } from 'i18next'
import { initReactI18next } from 'react-i18next'

import enTable from '../locales/en-US/table.json'
import enCommon from '../locales/en-US/common.json'

/**
 * The editor's strings (`table` and `common` of every locale), from `locales/<locale>/`: en-US's in
 * the bundle (every locale falls back to it, and `fromFiles.ts` reads it too), the others loaded
 * when asked for.
 */
const LOCALES = import.meta.glob<Record<string, unknown>>(['../locales/*/{table,common}.json', '!../locales/en-US/*'], { import: 'default' })
const EN_US: Record<string, Record<string, unknown>> = { table: enTable, common: enCommon }

function available() {
  return ['en-US', ...new Set(Object.keys(LOCALES).map((file) => file.split('/').at(-2) ?? ''))].filter(Boolean)
}

/** The locale of the editor's strings for the host's `locale`: the same, the same language, or `en-US`. */
export function tableLocale(locale: string) {
  const locales = available()
  if (locales.includes(locale)) return locale
  const language = locale.split('-')[0]
  return locales.find((candidate) => candidate.split('-')[0] === language) ?? 'en-US'
}

async function load(locale: string) {
  if (locale === 'en-US') return EN_US
  const resources: Record<string, Record<string, unknown>> = {}
  for (const namespace of ['table', 'common']) {
    const file = LOCALES[`../locales/${locale}/${namespace}.json`]
    if (file) resources[namespace] = await file()
  }
  return resources
}

/** An i18next instance for the table editor (it translates in the `table` namespace). */
export async function createTableI18n(hostLocale: string): Promise<i18n> {
  const locale = tableLocale(hostLocale)
  const resources: Record<string, Record<string, Record<string, unknown>>> = { 'en-US': await load('en-US') }
  if (locale !== 'en-US') resources[locale] = await load(locale)
  const instance = createInstance()
  await instance.use(initReactI18next).init({
    resources,
    lng: locale,
    fallbackLng: 'en-US',
    defaultNS: 'table',
    ns: ['table', 'common'],
    interpolation: { escapeValue: false },
    returnNull: false,
    react: { useSuspense: false },
  })
  return instance
}
