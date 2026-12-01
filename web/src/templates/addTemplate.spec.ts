// Add table, Blank table over the built engine (public/engine: `pnpm engine` first): the table
// comes with 10 empty records to type into, made with it in one step, so one Undo takes both back;
// a table from a template gets only the template's records.
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { beforeAll, describe, expect, it } from 'vitest'
import { createWorkerTableDataSource, type TableEngineAccess } from '../dataSource'
import { addTemplateToDocument } from './addTemplate'
import type { TableTemplateDefinition } from './tableTemplates'

type Doc = { execute(command: string, params: string): string; readonly revision: bigint | number; free(): void }
type DocClass = { create(name: string, width: number, height: number): Doc }

const engine = path.resolve(__dirname, '..', '..', 'public', 'engine')
let TableDocument: DocClass

beforeAll(async () => {
  const sdk = await import(/* @vite-ignore */ pathToFileURL(path.join(engine, 'kition_table_kit.js')).href)
  await sdk.default({ module_or_path: fs.readFileSync(path.join(engine, 'kition_table_kit_bg.wasm')) })
  TableDocument = sdk.TableDocument
})

function sourceOf(doc: Doc) {
  const access: TableEngineAccess = {
    run: async (command, params) => doc.execute(command, JSON.stringify(params)),
    invoke: async <T,>(name: string) => (doc as unknown as Record<string, () => T>)[name]!.call(doc),
    revision: () => Number(doc.revision),
  }
  return createWorkerTableDataSource(access, 'Tasks.ktable')
}

const call = <T,>(doc: Doc, method: string, params: Record<string, unknown> = {}) => (JSON.parse(doc.execute(method, JSON.stringify(params))) as { result: T }).result

const recordsOf = (doc: Doc, tableId: number) => call<{ items: Array<{ values: Record<string, unknown> }> }>(doc, 'record.list', { tableId, limit: 1000 }).items
const tableIds = (doc: Doc) => call<{ tables: Array<{ id: number }> }>(doc, 'file.get').tables.map((table) => table.id)

describe('Add table, Blank table', () => {
  it('starts the table with 10 empty records, which one Undo takes back with it', async () => {
    const doc = TableDocument.create('Tasks.ktable', 0, 0)
    const source = sourceOf(doc)
    const before = tableIds(doc)
    const tableId = await addTemplateToDocument(source, await source.documents.get({ documentId: 0 }))
    const records = recordsOf(doc, tableId)
    expect(records).toHaveLength(10)
    expect(records.every((record) => Object.values(record.values).every((value) => value == null))).toBe(true)
    // The blank table and its records are one step.
    call(doc, 'history.undo')
    expect(tableIds(doc)).toEqual(before)
    doc.free()
  })

  it('gives a table from a template only the template\'s records', async () => {
    const doc = TableDocument.create('Tasks.ktable', 0, 0)
    const source = sourceOf(doc)
    const template = {
      id: 'leads',
      tables: [{ title: 'Leads', fields: [{ title: 'Name', type: 'text', primary: true }], views: [{ title: 'Grid', type: 'grid' }], records: [{ Name: 'Ada' }] }],
      snapshot: { includeData: true },
    } as unknown as TableTemplateDefinition
    const tableId = await addTemplateToDocument(source, await source.documents.get({ documentId: 0 }), template)
    expect(recordsOf(doc, tableId).map((record) => Object.values(record.values).filter((value) => value != null))).toEqual([['Ada']])
    doc.free()
  })
})
