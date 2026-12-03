/**
 * Table's menus beside File (kit-editor's `fileTab`, with Table's own New Table from Files…): one
 * catalog of rows, declared in `defineKitUi` (main.tsx) and drawn by `EditorFrame` as drop-down
 * menus. Undo and Redo are the engine's rows; every other row is a `kit:` row the app runs on the
 * table editor shown (`TableEditorCommands`) or on the file (a new table, a new dashboard, the
 * sidebar). Labels are English here and translated by `tablePhrases`.
 */
import type { MenuRow } from '@kition/sdk/editor'
import type { TableEditorCommands } from './editor'

const row = (path: string[], label: string, command: string, shortcut: string | null = null): MenuRow => ({ path, label, command, shortcut })
const kit = (path: string[], label: string, name: string) => row(path, label, `kit:${name}`)
const SEPARATOR = (path: string[]): MenuRow => ({ path, label: '---', command: '---' })

const EDIT = ['Edit']
const INSERT = ['Insert']
const NEW_VIEW = ['Insert', 'New view']
const VIEW = ['View']
const ROW_HEIGHT = ['View', 'Row height']

/** The view types a new view can be, in the add-view menu's order. */
export const NEW_VIEW_TYPES = ['grid', 'gallery', 'kanban', 'calendar'] as const
/** The row heights, in the toolbar's order. */
export const ROW_HEIGHTS = ['short', 'medium', 'tall', 'extra_tall'] as const

/** The File menu's own row (KitCommon CM-S1, the kit's group). */
export const FROM_FILES = { label: 'New Table from Files…', command: 'kit:from-files' }

/** Every menu row but File's, in menu order. */
export const TABLE_MENUS: readonly MenuRow[] = [
  row(EDIT, 'Undo', 'edit.undo', 'Cmd+Z'),
  row(EDIT, 'Redo', 'edit.redo', 'Cmd+Shift+Z'),
  SEPARATOR(EDIT),
  kit(EDIT, 'Duplicate selected records', 'duplicate-records'),
  kit(EDIT, 'Delete selected records', 'delete-records'),
  SEPARATOR(EDIT),
  kit(EDIT, 'Search records', 'search-records'),

  kit(INSERT, 'New record', 'new-record'),
  kit(INSERT, 'New field', 'new-field'),
  SEPARATOR(INSERT),
  kit(NEW_VIEW, 'Grid view', 'new-view-grid'),
  kit(NEW_VIEW, 'Gallery view', 'new-view-gallery'),
  kit(NEW_VIEW, 'Kanban view', 'new-view-kanban'),
  kit(NEW_VIEW, 'Calendar view', 'new-view-calendar'),
  SEPARATOR(INSERT),
  kit(INSERT, 'New table…', 'new-table'),
  kit(INSERT, 'New dashboard', 'new-dashboard'),

  kit(VIEW, 'Fields…', 'fields'),
  kit(VIEW, 'Filter…', 'filter'),
  kit(VIEW, 'Sort…', 'sort'),
  kit(VIEW, 'Group…', 'group'),
  kit(VIEW, 'Freeze columns…', 'freeze'),
  kit(ROW_HEIGHT, 'Short', 'row-height-short'),
  kit(ROW_HEIGHT, 'Medium', 'row-height-medium'),
  kit(ROW_HEIGHT, 'Tall', 'row-height-tall'),
  kit(ROW_HEIGHT, 'Extra tall', 'row-height-extra_tall'),
  SEPARATOR(VIEW),
  kit(VIEW, 'Tables and dashboards', 'sidebar'),
]

/** Menus kept in a read-only document (File keeps its exports, Print… and Properties…). */
export const VIEW_MENUS = ['View']

/** The `table` strings of the English labels above (menu names, submenus and rows). */
const KEYS: Record<string, string> = {
  Edit: 'menus.edit',
  Insert: 'menus.insert',
  View: 'menus.view',
  Undo: 'menus.undo',
  Redo: 'menus.redo',
  'Duplicate selected records': 'menus.duplicateRecords',
  'Delete selected records': 'menus.deleteRecords',
  'Search records': 'menus.searchRecords',
  'New record': 'menus.newRecord',
  'New field': 'menus.newField',
  'New view': 'menus.newView',
  'Grid view': 'viewTypes.gridView',
  'Gallery view': 'viewTypes.galleryView',
  'Kanban view': 'viewTypes.kanbanView',
  'Calendar view': 'viewTypes.calendarView',
  'New table…': 'menus.newTable',
  'New dashboard': 'menus.newDashboard',
  'Fields…': 'menus.fields',
  'Filter…': 'menus.filter',
  'Sort…': 'menus.sort',
  'Group…': 'menus.group',
  'Freeze columns…': 'menus.freeze',
  'Row height': 'menus.rowHeight',
  Short: 'toolbar.rowHeight.short',
  Medium: 'toolbar.rowHeight.medium',
  Tall: 'toolbar.rowHeight.tall',
  'Extra tall': 'toolbar.rowHeight.extraTall',
  'Tables and dashboards': 'menus.sidebar',
  'New Table from Files…': 'kit.fromFiles.title',
}

/** The menus' English labels in the editor's language (`t` of the `table` strings); others pass through. */
export function tablePhrases(t: (key: string) => string) {
  return (english: string) => {
    const key = KEYS[english]
    if (!key) return english
    const text = t(key)
    // New Table from Files… opens a dialog: its row ends with an ellipsis, whatever the title has.
    return english.endsWith('…') && !text.endsWith('…') ? `${text}…` : text
  }
}

/** Rows that need a table shown (not a dashboard): the records, fields, views and their settings. */
const TABLE_ROWS = new Set([
  'kit:duplicate-records',
  'kit:delete-records',
  'kit:search-records',
  'kit:new-record',
  'kit:new-field',
  ...NEW_VIEW_TYPES.map((type) => `kit:new-view-${type}`),
  'kit:fields',
  'kit:filter',
  'kit:sort',
  'kit:group',
  'kit:freeze',
  ...ROW_HEIGHTS.map((height) => `kit:row-height-${height}`),
])
/** Rows that change nothing (kept in a read-only document). */
const LOOKING = new Set(['kit:search-records', 'kit:sidebar'])
/** Rows that only a grid view has. */
const GRID_ROWS = new Set(['kit:freeze', ...ROW_HEIGHTS.map((height) => `kit:row-height-${height}`)])

/**
 * Whether a row is left out: with no table shown, its table rows; in a read-only document, every
 * row that changes the file; outside a grid view, the grid's settings; without records checked,
 * the rows that act on them.
 */
export function hiddenRow(command: string, editor: TableEditorCommands | null, readOnly: boolean) {
  if (readOnly && !LOOKING.has(command)) return true
  if (!TABLE_ROWS.has(command)) return false
  if (!editor) return true
  if (GRID_ROWS.has(command) && editor.viewMode !== 'grid') return true
  if ((command === 'kit:duplicate-records' || command === 'kit:delete-records') && editor.selectedCount === 0) return true
  return false
}
