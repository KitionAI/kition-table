import type { KitEngineInfo, KitModuleManifest } from '@kition/sdk/editor'
import { engineFonts } from './editor/table/canvas/gridFonts'
import manifest from '../../kit.json'

/**
 * The engine, from this package's own folder, with the faces the grid's bands are shaped with
 * (the package's `fonts/`, the files the page draws them with: platform rule E9, `addFont`):
 * Inter first, the others once the engine's text wants them (`lazyFonts`).
 */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.table',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_table_kit',
    documentClass: 'TableDocument',
    // The shared comment commands (kit.json `collaboration.comments`): a person who may only
    // comment runs these in a read-only session.
    commentCommands: manifest.collaboration.comments.commands,
    sharedComments: true,
    ...engineFonts(new URL('./fonts/', document.baseURI).href),
  }
}

/**
 * What the shell shows: the tables and dashboards by the ids the editor's commands take (the
 * table's integer, the dashboard's key), from `file.outline`, and whether the file is read-only.
 * `inspect()` names them by the typed ids an agent reads (`table:…`, `dashboard:…`), which the
 * editor's commands do not take.
 */
export type TableInfo = {
  tables: Array<{ id: number; title: string }>
  dashboards: Array<{ id: string; title: string }>
  readOnly: string | null
}

/** The engine's state the session keeps: whether the file is read-only (`inspect()`). */
export function describe(info: KitEngineInfo): Pick<TableInfo, 'readOnly'> {
  const inspected = info.inspected as { readOnly?: string | null }
  return { readOnly: inspected.readOnly ?? null }
}

/** The tables and dashboards `file.outline` answers (its JSON text), in the document's order. */
export function outlineInfo(text: string | null): Pick<TableInfo, 'tables' | 'dashboards'> {
  const answer = (text ? JSON.parse(text) : null) as { items?: Array<{ id: string; title: string; kind: string }> } | null
  const items = answer?.items ?? []
  return {
    tables: items.filter((item) => item.kind === 'table').map((item) => ({ id: Number(item.id), title: item.title })),
    dashboards: items.filter((item) => item.kind === 'dashboard').map((item) => ({ id: item.id, title: item.title })),
  }
}
