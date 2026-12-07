/**
 * Which files the table imports, by name: CSV and TSV text, Excel workbooks (`.xlsx`, `.xlsm`, and
 * the legacy `.xls`), and OpenDocument spreadsheets (`.ods`), as the engine's `file.previewImport`
 * reads them.
 */
export const IMPORT_EXTENSIONS = ['csv', 'tsv', 'xlsx', 'xlsm', 'xls', 'ods'] as const

/** The file chooser's `accept` for an import: the extensions, and their media types. */
export const IMPORT_ACCEPT = [
  ...IMPORT_EXTENSIONS.map((extension) => `.${extension}`),
  'text/csv',
  'text/tab-separated-values',
  'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  'application/vnd.ms-excel.sheet.macroEnabled.12',
  'application/vnd.ms-excel',
  'application/vnd.oasis.opendocument.spreadsheet',
].join(',')

/**
 * What a file is to the import:
 * - `spreadsheet`: a file it imports.
 * - `lockFile`: the lock file an office suite keeps beside a workbook it has open (Microsoft
 *   Office's `~$name.xlsx`, WPS Office's `.~name.xlsx`, LibreOffice's `.~lock.name.xlsx#`). It
 *   holds who opened the workbook, not its sheets.
 * - `other`: anything else.
 */
export type ImportFileKind = 'spreadsheet' | 'lockFile' | 'other'

export function importFileKind(name: string): ImportFileKind {
  const base = name.split(/[\\/]/).pop() ?? name
  if (base.startsWith('~$') || base.startsWith('.~')) return 'lockFile'
  const extension = base.includes('.') ? base.slice(base.lastIndexOf('.') + 1).toLowerCase() : ''
  return (IMPORT_EXTENSIONS as readonly string[]).includes(extension) ? 'spreadsheet' : 'other'
}

/** The name of a table imported from `name`: the file's name without an import extension. */
export function importTitle(name: string) {
  const pattern = new RegExp(`\\.(?:${IMPORT_EXTENSIONS.join('|')})$`, 'i')
  return name.replace(pattern, '').trim()
}

/** What a file dragged from the computer is over: a record cell's field, and whether files dropped there are added to it (a writable attachment cell). Null off the cells. */
export type FileDropTarget = { field: { title: string }; attaches: boolean } | null

/** What a drag of files from the computer shows while it is over the table, as a `fileDrop` string key. */
export type FileDragHint =
  | { key: 'fileDrop.attachHint'; values: { field: string } }
  | { key: 'fileDrop.importHint'; values: { table: string } }
  | { key: 'fileDrop.attachOnlyHint'; values: Record<string, never> }

export function fileDragHint(target: FileDropTarget, table: string, canImport: boolean): FileDragHint {
  if (target?.attaches) return { key: 'fileDrop.attachHint', values: { field: target.field.title } }
  if (canImport) return { key: 'fileDrop.importHint', values: { table } }
  return { key: 'fileDrop.attachOnlyHint', values: {} }
}

/**
 * What a drop of `files` from the computer does: `attach` (the attachment cell under it adds them),
 * `import` (the one spreadsheet dropped opens the import dialog), or `refuse` with the message that
 * says why and what to do instead (a `fileDrop` string key and its values).
 */
export type FileDropOutcome =
  | { kind: 'attach' }
  | { kind: 'import'; file: File }
  | { kind: 'refuse'; key: string; values: Record<string, string> }

export function fileDropOutcome(files: File[], target: FileDropTarget, canImport: boolean): FileDropOutcome {
  if (target?.attaches) return { kind: 'attach' }
  const lockFile = files.find((file) => importFileKind(file.name) === 'lockFile')
  if (lockFile) return { kind: 'refuse', key: 'fileDrop.lockFile', values: { name: lockFile.name } }
  const sheets = files.filter((file) => importFileKind(file.name) === 'spreadsheet')
  if (canImport && sheets.length === 1 && files.length === 1) return { kind: 'import', file: sheets[0] }
  if (canImport && sheets.length > 0) return { kind: 'refuse', key: 'fileDrop.oneAtATime', values: {} }
  const name = files.length === 1 ? files[0].name : String(files.length)
  const many = files.length === 1 ? '' : 'Many'
  if (target) return { kind: 'refuse', key: `fileDrop.notAttachmentField${many}`, values: { name, field: target.field.title } }
  return { kind: 'refuse', key: canImport ? `fileDrop.unsupported${many}` : `fileDrop.attachOnly${many}`, values: { name } }
}
