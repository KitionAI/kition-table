import { CalendarDaysIcon as CalendarDays, CheckIcon as Check, CircleDotIcon as CircleDot, FileTextIcon as FileText, HashIcon as Hash, Link2Icon as Link2, StarIcon as Star, Table2Icon as Table2, UserIcon as User, WorkflowIcon as Workflow, GalleryHorizontalEndIcon as GalleryHorizontalEnd, SquareKanbanIcon as KanbanSquare, CaseSensitiveIcon as CaseSensitive, type IconComponent } from '@kition/tessera/icons/react'
import type {
  DataAttachment,
  DataField,
  DataFieldOptions,
  DataFieldType,
  DataRecordValue,
  DataView,
  DataViewType,
} from '../../types/dataDocument'
// The filter barrel also exports the popover components, which import this
// module; reach the pure modules directly so the graph stays acyclic.
export { createEmptyFilterCondition, createEmptyFilterGroup } from '../filter/types'
export { countFilterConditions, filterTreeHasActiveCondition } from '../filter/tree'
export type { FilterConjunction, FilterOperator } from '../../types/tableFilter'
import type { FilterCondition, FilterGroup, FilterNode } from '../../types/tableFilter'
import { assetHashOfURL } from './assetAttachments'
export type DataInlineFilterCondition = FilterCondition
export type DataInlineFilterGroup = FilterGroup
export type DataInlineFilterNode = FilterNode

export const fieldTypes: Array<{ value: DataFieldType; label: string; labelKey: string }> = [
  { value: 'text', label: 'Text', labelKey: 'fieldTypes.text' },
  { value: 'longText', label: 'Long text', labelKey: 'fieldTypes.longText' },
  { value: 'number', label: 'Number', labelKey: 'fieldTypes.number' },
  { value: 'date', label: 'Date', labelKey: 'fieldTypes.date' },
  { value: 'datetime', label: 'Datetime', labelKey: 'fieldTypes.datetime' },
  { value: 'singleSelect', label: 'Select', labelKey: 'fieldTypes.singleSelect' },
  { value: 'multiSelect', label: 'Multi select', labelKey: 'fieldTypes.multiSelect' },
  { value: 'checkbox', label: 'Checkbox', labelKey: 'fieldTypes.checkbox' },
  { value: 'rating', label: 'Rating', labelKey: 'fieldTypes.rating' },
  { value: 'url', label: 'URL', labelKey: 'fieldTypes.url' },
  { value: 'attachment', label: 'Attachment', labelKey: 'fieldTypes.attachment' },
  { value: 'documentLink', label: 'Document', labelKey: 'fieldTypes.documentLink' },
  { value: 'user', label: 'User', labelKey: 'fieldTypes.user' },
  { value: 'linkToRecord', label: 'Link to record', labelKey: 'fieldTypes.linkToRecord' },
  { value: 'lookup', label: 'Lookup', labelKey: 'fieldTypes.lookup' },
  { value: 'rollup', label: 'Rollup', labelKey: 'fieldTypes.rollup' },
  { value: 'formula', label: 'Formula', labelKey: 'fieldTypes.formula' },
  { value: 'button', label: 'Button', labelKey: 'fieldTypes.button' },
  { value: 'autoNumber', label: 'Auto number', labelKey: 'fieldTypes.autoNumber' },
  { value: 'createdTime', label: 'Created time', labelKey: 'fieldTypes.createdTime' },
  { value: 'lastModifiedTime', label: 'Last modified time', labelKey: 'fieldTypes.lastModifiedTime' },
  { value: 'createdBy', label: 'Created by', labelKey: 'fieldTypes.createdBy' },
  { value: 'lastModifiedBy', label: 'Last modified by', labelKey: 'fieldTypes.lastModifiedBy' },
]

export type DataInlineViewMode = DataViewType
export type SortDirection = 'ascending' | 'descending'
export type ToolbarPanel = 'hidden' | 'filter' | 'sort' | 'group' | 'cover' | 'field' | 'rowHeight' | 'freeze' | null
export type ImagePreviewState = { items: DataAttachment[]; index: number } | null
export type RowDropPosition = 'before' | 'after'
export type RecordContextMenuState = { recordId: number; x: number; y: number } | null
export type ColumnHeaderMenuState = { fieldId: number; x: number; y: number } | null
/** One of a view's sorts (`sorts`, the view's `Sort` objects); `fieldId` as the engine answers it. */
export type DataInlineSortItem = {
  id: string
  fieldName: string
  fieldId?: number
  direction: SortDirection
}
/** One of a view's groups (`groups`, the view's `Group` objects). */
export type DataInlineGroupItem = {
  id: string
  fieldName: string
  fieldId?: number
  direction: SortDirection
}
export type DataInlineViewConfig = {
  hiddenFieldNames?: string[]
  filterTree?: DataInlineFilterGroup
  sorts?: DataInlineSortItem[]
  groups?: DataInlineGroupItem[]
  coverFieldName?: string
  rowHeight?: GridRowHeightKey
  frozenColumnCount?: number
}
export type GridCellSelection = { recordId: number | null; fieldName: string } | null

export type GridRowHeightKey = 'short' | 'medium' | 'tall' | 'extraTall'


export const selectPalette = ['green', 'blue', 'yellow', 'red', 'purple', 'gray'] as const
/** The colour an option tone is drawn in where the editor shows it as a sample (the option colour picker). */
export const selectToneColors: Record<(typeof selectPalette)[number], string> = {
  green: 'var(--tint-mint)',
  blue: 'var(--tint-sky)',
  yellow: 'var(--tint-yellow-bold)',
  red: 'var(--tint-rose)',
  purple: 'var(--tint-lavender)',
  gray: 'var(--tint-gray)',
}
/** A column's colours: the same palette as the choices' (`{"preset": "<name>"}`, the shared kdm.Color names). */
export const fieldColorTones = [
  { value: 'gray', label: 'Gray', labelKey: 'colorTones.gray' },
  { value: 'yellow', label: 'Yellow', labelKey: 'colorTones.yellow' },
  { value: 'blue', label: 'Blue', labelKey: 'colorTones.blue' },
  { value: 'purple', label: 'Purple', labelKey: 'colorTones.purple' },
  { value: 'green', label: 'Green', labelKey: 'colorTones.green' },
  { value: 'red', label: 'Red', labelKey: 'colorTones.red' },
] as const

const fieldToneByType: Partial<Record<DataFieldType, string>> = {
  text: 'gray',
  longText: 'gray',
  number: 'yellow',
  date: 'blue',
  datetime: 'blue',
  singleSelect: 'purple',
  multiSelect: 'purple',
  checkbox: 'green',
  url: 'blue',
  documentLink: 'blue',
}

export const viewTypeOptions: Array<{ kind: DataInlineViewMode; label: string; labelKey: string }> = [
  { kind: 'grid', label: 'Grid view', labelKey: 'viewTypes.grid' },
  { kind: 'gallery', label: 'Gallery view', labelKey: 'viewTypes.gallery' },
  { kind: 'kanban', label: 'Kanban view', labelKey: 'viewTypes.kanban' },
  { kind: 'calendar', label: 'Calendar view', labelKey: 'viewTypes.calendar' },
]

export function getViewTypeLabelKey(type: DataInlineViewMode) {
  return viewTypeOptions.find((item) => item.kind === type)?.labelKey || 'viewTypes.fallback'
}

/**
 * A view's title to show: its own, or for the legacy default titles of a grid ("All tasks", "All
 * messages") the grid view's name, in the editor's language when `translate` is given.
 */
export function normalizeLegacyViewTitle(view: Pick<DataView, 'title' | 'kind'>, translate?: (key: string) => string) {
  const title = (view.title || '').trim()
  if (view.kind === 'grid' && ['all tasks', 'all messages'].includes(title.toLowerCase())) {
    return translate ? translate('viewTypes.gridView') : 'Grid view'
  }
  return title
}

export function getFieldTypeLabelKey(type: DataFieldType) {
  return fieldTypes.find((item) => item.value === type)?.labelKey
}

export function getViewTypeLabel(type: DataInlineViewMode) {
  return viewTypeOptions.find((item) => item.kind === type)?.label || 'View'
}

/** A view type's icon, for a component that draws it (a menu row). */
export function viewIconComponent(type: DataInlineViewMode): IconComponent {
  if (type === 'kanban') return KanbanSquare
  if (type === 'calendar') return CalendarDays
  if (type === 'gallery') return GalleryHorizontalEnd
  return Table2
}

export function getViewIcon(type: DataInlineViewMode, className = 'size-4') {
  const Icon = viewIconComponent(type)
  return <Icon className={className} />
}

/** A new view's title: its type's name (`label`, the editor's language; English by default), numbered after the first. */
export function nextViewTitle(type: DataInlineViewMode, views: DataView[], label = getViewTypeLabel(type)) {
  const baseTitle = label
  const sameTypeCount = views.filter((view) => view.kind === type).length
  return sameTypeCount > 0 ? `${baseTitle} ${sameTypeCount + 1}` : baseTitle
}

export function parseMarker(content: string) {
  try {
    const value = JSON.parse(content) as { data_document_id?: number; id?: number }
    return Number(value.data_document_id || value.id || 0) || null
  } catch {
    return null
  }
}

export function displayValue(value: DataRecordValue | unknown) {
  if (Array.isArray(value)) return value.map((item) => displayValue(item)).filter(Boolean).join(', ')
  if (value && typeof value === 'object') {
    const record = value as Record<string, unknown>
    return String(record.name || record.title || record.display || record.url || record.href || record.rowKey || '')
  }
  if (value === null || value === undefined) return ''
  return String(value)
}

export function findImageLikeString(value: unknown): string {
  if (typeof value === 'string') {
    const text = value.trim()
    if (!text) return ''
    if (/^(https?:|data:image\/|blob:|file:)/i.test(text)) return text
    if (/\.(png|jpe?g|gif|webp|avif|svg)(\?.*)?$/i.test(text)) return text
    try {
      return findImageLikeString(JSON.parse(text))
    } catch {
      return ''
    }
  }
  if (Array.isArray(value)) {
    for (const item of value) {
      const result = findImageLikeString(item)
      if (result) return result
    }
  }
  if (value && typeof value === 'object') {
    const record = value as Record<string, unknown>
    // An asset the host keeps: an image when its type says so.
    const mime = typeof record.mimeType === 'string' ? record.mimeType : typeof record.type === 'string' ? record.type : ''
    if (assetHashOfURL(record.url) && /^image\//i.test(mime)) return String(record.url).trim()
    for (const key of ['url', 'src', 'href', 'download_url', 'thumbnail', 'thumb']) {
      const result = findImageLikeString(record[key])
      if (result) return result
    }
  }
  return ''
}

export function attachmentNameFromURL(url: string) {
  try {
    const parsed = new URL(url, 'http://kition.local')
    const name = decodeURIComponent(parsed.pathname.split('/').filter(Boolean).pop() || '')
    return name || 'attachment'
  } catch {
    const name = decodeURIComponent(url.split(/[/?#]/)[0]?.split('/').filter(Boolean).pop() || '')
    return name || 'attachment'
  }
}

export function parseUrlValue(value: unknown): { href: string; label: string } | null {
  const text =
    typeof value === 'string'
      ? value.trim()
      : displayValue(value as DataRecordValue).trim()
  if (!text) return null
  if (/^https?:\/\//i.test(text)) {
    return { href: text, label: text }
  }
  if (/^[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+)+(?:[/?#].*)?$/i.test(text)) {
    return { href: `https://${text}`, label: text }
  }
  return null
}

export function normalizeAttachmentValue(value: unknown): DataAttachment[] {
  if (value === null || value === undefined || value === '') return []
  if (Array.isArray(value)) return value.flatMap((item) => normalizeAttachmentValue(item))
  if (typeof value === 'string') {
    const text = value.trim()
    if (!text) return []
    try {
      return normalizeAttachmentValue(JSON.parse(text))
    } catch {
      return [{ name: attachmentNameFromURL(text), url: text }]
    }
  }
  if (value && typeof value === 'object') {
    const record = value as Record<string, unknown>
    const url = findImageLikeString(record) || String(record.url || record.src || record.href || '').trim()
    if (!url) return []
    const mimeType =
      typeof record.mimeType === 'string'
        ? record.mimeType
        : typeof record.type === 'string'
          ? record.type
          : undefined
    const sizeBytes =
      typeof record.sizeBytes === 'number'
        ? record.sizeBytes
        : typeof record.size === 'number'
          ? record.size
          : undefined
    return [{
      name: String(record.name || record.filename || record.fileName || attachmentNameFromURL(url)),
      url,
      mimeType,
      sizeBytes,
    }]
  }
  return []
}

export function extractClipboardFiles(clipboardData: DataTransfer | null) {
  const files: File[] = []
  if (!clipboardData) return files
  Array.from(clipboardData.items || []).forEach((item) => {
    if (item.kind === 'file') {
      const file = item.getAsFile()
      if (file) files.push(file)
    }
  })
  Array.from(clipboardData.files || []).forEach((file) => {
    if (!files.some((item) => item.name === file.name && item.size === file.size && item.type === file.type)) files.push(file)
  })
  return files
}

/**
 * The words that say a box is not checked, the same ones an import reads (`checkbox_word`,
 * `crates/engine/file/src/checkbox.rs`; both are tested by its `tests/checkbox_words.json`), and
 * nothing: an empty cell.
 */
const UNCHECKED_WORD = /^(false|no|n|0|off|unchecked|\u5426|\u2717|\u2718|\u2610)?$/i

export function coerceValue(field: DataField, raw: DataRecordValue): DataRecordValue {
  // A paste says it in words: a copied unchecked cell is "false". Any other text checks the box.
  if (field.kind === 'checkbox') return typeof raw === 'string' ? !UNCHECKED_WORD.test(raw.trim()) : Boolean(raw)
  if (field.kind === 'rating' && typeof raw === 'string') {
    if (!raw.trim()) return null
    return Number.isFinite(Number(raw)) ? Number(raw) : raw
  }
  if (field.kind === 'attachment') return normalizeAttachmentValue(raw)
  if (field.kind === 'number') {
    if (typeof raw !== 'string' || !raw.trim()) return null
    const value = Number(raw)
    return Number.isFinite(value) ? value : null
  }
  if (field.kind === 'multiSelect') {
    return typeof raw === 'string' ? raw.split(',').map((item) => item.trim()).filter(Boolean) : []
  }
  return typeof raw === 'boolean' ? String(raw) : raw
}

export function emptyRecordValues(fields: DataField[]) {
  const primaryField = fields.find((field) => field.isPrimary) || fields[0]
  return primaryField ? { [primaryField.name]: 'New page' } : {}
}

/** A field type's icon, for a component that draws it (a menu row); text types draw "Aa". */
export function fieldIconComponent(field: DataField): IconComponent {
  if (field.kind === 'number' || field.kind === 'autoNumber') return Hash
  if (field.kind === 'date' || field.kind === 'datetime' || field.kind === 'createdTime' || field.kind === 'lastModifiedTime') return CalendarDays
  if (field.kind === 'url' || field.kind === 'documentLink' || field.kind === 'linkToRecord') return Link2
  if (field.kind === 'checkbox') return Check
  if (field.kind === 'longText') return FileText
  if (field.kind === 'rating') return Star
  if (field.kind === 'user' || field.kind === 'createdBy' || field.kind === 'lastModifiedBy') return User
  if (field.kind === 'button') return CircleDot
  if (field.kind === 'lookup' || field.kind === 'rollup') return Workflow
  return CaseSensitive
}

export function getFieldIcon(field: DataField) {
  const Icon = fieldIconComponent(field)
  if (Icon === CaseSensitive) return <span className="data-inline-field-type-aa">Aa</span>
  return <Icon className="size-4" />
}

export function getSortDirectionLabels(
  fieldType: DataFieldType,
): { asc: string; desc: string } {
  switch (fieldType) {
    case 'text':
    case 'longText':
    case 'url':
    case 'singleSelect':
      return { asc: 'A → Z', desc: 'Z → A' }
    case 'number':
    case 'rating':
    case 'autoNumber':
      return { asc: '1 → 9', desc: '9 → 1' }
    case 'date':
    case 'datetime':
    case 'createdTime':
    case 'lastModifiedTime':
      return { asc: 'Earliest → Latest', desc: 'Latest → Earliest' }
    case 'checkbox':
      return { asc: 'Unchecked → Checked', desc: 'Checked → Unchecked' }
    default:
      return { asc: 'Ascending', desc: 'Descending' }
  }
}

export function getSortDirectionLabelKeys(
  fieldType: DataFieldType,
): { asc: string; desc: string } {
  switch (fieldType) {
    case 'text':
    case 'longText':
    case 'url':
    case 'singleSelect':
      return { asc: 'sortDirection.textAsc', desc: 'sortDirection.textDesc' }
    case 'number':
    case 'rating':
    case 'autoNumber':
      return { asc: 'sortDirection.numberAsc', desc: 'sortDirection.numberDesc' }
    case 'date':
    case 'datetime':
    case 'createdTime':
    case 'lastModifiedTime':
      return { asc: 'sortDirection.dateAsc', desc: 'sortDirection.dateDesc' }
    case 'checkbox':
      return { asc: 'sortDirection.checkboxAsc', desc: 'sortDirection.checkboxDesc' }
    default:
      return { asc: 'sortDirection.ascending', desc: 'sortDirection.descending' }
  }
}

export function getFieldTypeLabel(type: DataFieldType) {
  return fieldTypes.find((item) => item.value === type)?.label || type
}

export function getSelectTone(value: string) {
  // Agent-generated choices are typed string[] but can arrive as numbers; coerce
  // so the char iteration below never throws "value is not iterable".
  let hash = 0
  for (const char of String(value ?? '')) {
    hash = (hash + char.charCodeAt(0)) % selectPalette.length
  }
  return selectPalette[hash]
}

export function normalizeChoiceList(field: DataField): string[] {
  const raw = field.options?.choices
  if (!Array.isArray(raw)) return []
  const seen = new Set<string>()
  const result: string[] = []
  for (const choice of raw) {
    // Choices are typed string[] but agent-generated data can arrive as numbers
    // or objects like {name}; displayValue collapses each to a renderable string.
    const label = displayValue(choice as DataRecordValue).trim()
    if (!label || seen.has(label)) continue
    seen.add(label)
    result.push(label)
  }
  return result
}

/** A choice's colour as the engine stores and answers it: `{ preset: '<tone>' }`. */
export type ChoiceTone = { preset: string }

/** The tone names of a select field's choices, by choice name: the engine answers each as `{ preset }`. */
export function getChoiceToneMap(field: DataField) {
  const raw = field.options?.choiceTones
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {}
  const tones: Record<string, string> = {}
  for (const [name, tone] of Object.entries(raw as Record<string, unknown>)) {
    const preset = tone && typeof tone === 'object' ? (tone as Partial<ChoiceTone>).preset : undefined
    if (typeof preset === 'string') tones[name] = preset
  }
  return tones
}

export function normalizeChoiceTone(tone: string) {
  return selectPalette.some((item) => item === tone) ? tone : ''
}

export function getSelectChoiceTone(field: DataField, value: string) {
  return normalizeChoiceTone(getChoiceToneMap(field)[value] || '') || getSelectTone(value)
}

export function getFieldTone(field: DataField) {
  const columnTone = field.options?.columnTone
  const preset = columnTone && typeof columnTone === 'object' ? (columnTone as Partial<ChoiceTone>).preset : undefined
  const optionTone = typeof preset === 'string' ? preset : ''
  if (fieldColorTones.some((item) => item.value === optionTone)) return optionTone
  return fieldToneByType[field.kind] || 'gray'
}

/**
 * The rows and cells of a pasted text. Cells are separated by tabs, as the grid
 * (`serializeCells`) and spreadsheets copy them, so a text without a tab is one cell a line, its
 * commas included; only two or more rows of as many cells each (two at least) are read as CSV.
 * Line breaks alone hold no cell, and the mark a text copied from a file may start with is no part
 * of its first cell.
 */
export function parsePastedTable(text: string): string[][] {
  const lines = text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').replace(/\n$/, '')
  if (!/[^\n]/.test(lines)) return []
  if (!lines.includes('\t')) {
    const rows = delimitedRows(lines, ',', false)
    if (rows.length > 1 && rows[0].length > 1 && rows.every((row) => row.length === rows[0].length)) return rows.map((row) => row.map((cell) => cell.trim()))
  }
  return delimitedRows(lines, '\t')
}

/**
 * `text` cut at `delimiter` and at line breaks, except in a cell in quotes (`quotedCell`). Without
 * `blankLines` a line of nothing but spaces is no row; one of an empty cell in quotes (`""`) is.
 */
function delimitedRows(text: string, delimiter: string, blankLines = true): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  for (let at = 0; ; at += 1) {
    const quoted = quotedCell(text, at, delimiter)
    let end = quoted?.end ?? at
    if (!quoted) while (end < text.length && text[end] !== delimiter && text[end] !== '\n') end += 1
    row.push(quoted?.cell ?? text.slice(at, end))
    if (end >= text.length || text[end] === '\n') {
      if (blankLines || quoted || row.length > 1 || row[0].trim()) rows.push(row)
      row = []
    }
    if (end >= text.length) return rows
    at = end
  }
}

/**
 * The cell in quotes that starts at `at` (`""` in it is a quote) and where it ends, or null: a cell
 * the quotes are not around the whole of (`"Hello," she said`) is its text as written. Spaces
 * beside the quotes of a CSV cell are not part of it.
 */
function quotedCell(text: string, at: number, delimiter: string): { cell: string; end: number } | null {
  const past = (from: number) => {
    let next = from
    if (delimiter === ',') while (text[next] === ' ') next += 1
    return next
  }
  let start = past(at)
  if (text[start] !== '"') return null
  let cell = ''
  for (;;) {
    const quote = text.indexOf('"', start + 1)
    if (quote < 0) return null
    cell += text.slice(start + 1, quote)
    if (text[quote + 1] !== '"') {
      const end = past(quote + 1)
      return end >= text.length || text[end] === delimiter || text[end] === '\n' ? { cell, end } : null
    }
    cell += '"'
    start = quote + 1
  }
}

export function reorderById<T extends { id: number }>(items: T[], sourceId: number, targetId: number) {
  const sourceIndex = items.findIndex((item) => item.id === sourceId)
  const targetIndex = items.findIndex((item) => item.id === targetId)
  if (sourceIndex < 0 || targetIndex < 0 || sourceIndex === targetIndex) return items
  const nextItems = [...items]
  const [moved] = nextItems.splice(sourceIndex, 1)
  nextItems.splice(targetIndex, 0, moved)
  return nextItems
}

export function readViewConfig(view?: DataView | null): DataInlineViewConfig {
  return (view?.config || {}) as DataInlineViewConfig
}

export function kanbanGroupToValue(field: DataField, group: string): string | boolean {
  if (field.kind === 'checkbox') return group === 'true'
  if (group === 'Empty') return ''
  return group
}

export type FieldSaveUpdates = {
  title?: string
  kind?: DataFieldType
  readonly?: boolean
  options?: DataFieldOptions | null
  formula?: string
}
