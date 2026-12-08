import { describe, expect, it, vi } from 'vitest'
import { TABLE_MENUS, hiddenRow, tablePhrases } from './menus'
import type { TableEditorCommands } from './editor'
import en from '../locales/en-US/table.json'
import zh from '../locales/zh-CN/table.json'

const editor = (patch: Partial<TableEditorCommands> = {}): TableEditorCommands => ({
  readOnly: false,
  viewMode: 'grid',
  views: [{ id: 1, title: 'Grid view', kind: 'grid' }],
  activeViewId: 1,
  rowHeight: 'short',
  selectedCount: 0,
  run: vi.fn(),
  ...patch,
})

/** A `t` over one locale's `table` strings. */
const strings = (catalog: Record<string, unknown>) => (key: string) => {
  const found = key.split('.').reduce<unknown>((node, part) => (node as Record<string, unknown> | undefined)?.[part], catalog)
  return typeof found === 'string' ? found : key
}

describe("Table's menus", () => {
  it('has Edit, Insert and View, each row translated in every shipped locale', () => {
    expect([...new Set(TABLE_MENUS.map((row) => row.path[0]))]).toEqual(['Edit', 'Insert', 'View'])
    for (const catalog of [en, zh]) {
      const phrase = tablePhrases(strings(catalog))
      const labels = TABLE_MENUS.filter((row) => row.command !== '---').flatMap((row) => [...row.path, row.label])
      // Every label has a string of its own (none falls back to the key).
      for (const label of labels) expect(phrase(label)).not.toMatch(/^(menus|viewTypes|toolbar)\./)
    }
    expect(tablePhrases(strings(zh))('New record')).toBe('新记录')
    expect(tablePhrases(strings(zh))('Insert')).toBe('插入')
  })

  it('leaves out the table rows while no table is shown', () => {
    expect(hiddenRow('kit:new-record', null, false)).toBe(true)
    expect(hiddenRow('kit:filter', null, false)).toBe(true)
    expect(hiddenRow('kit:new-table', null, false)).toBe(false)
    expect(hiddenRow('kit:new-dashboard', null, false)).toBe(false)
    expect(hiddenRow('kit:sidebar', null, false)).toBe(false)
    expect(hiddenRow('edit.undo', null, false)).toBe(false)
  })

  it('offers the grid settings in a grid view only, and the selection rows with records checked', () => {
    expect(hiddenRow('kit:freeze', editor(), false)).toBe(false)
    expect(hiddenRow('kit:row-height-tall', editor(), false)).toBe(false)
    expect(hiddenRow('kit:freeze', editor({ viewMode: 'kanban' }), false)).toBe(true)
    expect(hiddenRow('kit:row-height-tall', editor({ viewMode: 'gallery' }), false)).toBe(true)
    expect(hiddenRow('kit:filter', editor({ viewMode: 'kanban' }), false)).toBe(false)
    expect(hiddenRow('kit:delete-records', editor(), false)).toBe(true)
    expect(hiddenRow('kit:delete-records', editor({ selectedCount: 2 }), false)).toBe(false)
    expect(hiddenRow('kit:duplicate-records', editor({ selectedCount: 2 }), false)).toBe(false)
  })

  it('keeps only the rows that change nothing in a read-only document', () => {
    const kept = TABLE_MENUS.filter((row) => row.command !== '---' && !hiddenRow(row.command, editor({ readOnly: true }), true)).map((row) => row.command)
    expect(kept).toEqual(['kit:search-records', 'kit:sidebar'])
  })
})
