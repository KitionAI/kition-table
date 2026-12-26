import type {
  DataImportPreview,
  DataImportResult,
  ExecuteDataImportPayload,
  TableHost,
} from './editor'
import type { DataImportExecuteRequest, DataImportPreviewRequest } from './editor/contracts/data-import'
import { toBase64, type EngineTableDataSource } from './dataSource'

/** What every import command carries besides its request: the file's name and its bytes in base64. */
type FileParams = { fileName: string; content: string }

async function fileParams(file: File): Promise<FileParams> {
  return { fileName: file.name, content: toBase64(new Uint8Array(await file.arrayBuffer())) }
}

/** How many records {@link holdsNothing} reads at a time. */
const RECORDS_PAGE = 500

/**
 * Whether every record of a table is empty, as the ones a blank table starts with are. Reads up to
 * the first record that holds something; records that cannot be read may hold something. A page
 * starts after a record's place in the table (`offset` is a place, and deleted records leave gaps),
 * so the next one is asked for from the last record's.
 */
async function holdsNothing(source: EngineTableDataSource, documentId: number, tableId: number): Promise<boolean> {
  const empty = (value: unknown) => value == null || (typeof value === 'string' && !value.trim()) || (Array.isArray(value) && !value.length)
  try {
    for (let offset = 0; ; ) {
      const { items } = await source.records.list({ documentId, tableId, limit: RECORDS_PAGE, offset })
      if (items.some((record) => !Object.values(record.values ?? {}).every(empty))) return false
      if (items.length < RECORDS_PAGE) return true
      const last = items[items.length - 1].order
      if (!(last > offset)) return false
      offset = last
    }
  } catch {
    return false
  }
}

/**
 * The engine's `schemaMode` for an import. `auto` lets a table still in the shape a new document
 * starts with (Title, Status, Notes) take the file's columns, which deletes its records: only where
 * the person chose Replace, or where no record holds anything. Every other Append is `preserve`,
 * which keeps the table's fields and records and adds a field for a column no field has the title of.
 */
async function schemaModeOf(source: EngineTableDataSource, target: DataImportExecuteRequest['target'], writeMode: string): Promise<DataImportExecuteRequest['schemaMode']> {
  if (target.kind !== 'existingTable' || writeMode === 'replace') return 'auto'
  return (await holdsNothing(source, target.documentId, target.tableId)) ? 'auto' : 'preserve'
}

/**
 * CSV, TSV, and workbook (XLSX, XLSM, XLS, ODS) import in the page, through the engine: `file.previewImport` reads the file
 * and infers its fields (the data-import contract's preview request, plus the file), and
 * `file.runImport` writes it into a table of the open document, or a new one, in one engine
 * command (an Undo step), and answers the import's result. The file goes with both requests, so
 * the engine keeps nothing between them.
 */
export function engineFileImport(source: EngineTableDataSource): NonNullable<TableHost['fileImport']> {
  // The bytes are read once per prepared file.
  const read = new WeakMap<File, Promise<FileParams>>()
  const bytesOf = (file: File) => {
    let params = read.get(file)
    if (!params) read.set(file, (params = fileParams(file)))
    return params
  }

  return {
    async prepare(file, options) {
      const request: DataImportPreviewRequest = {
        source: { kind: 'upload', uploadName: file.name },
        ...(options?.sheet ? { sheet: options.sheet } : {}),
      }
      const preview = await source.command<DataImportPreview>('file.previewImport', { ...request, ...(await bytesOf(file)) })
      return { file, preview }
    },
    async execute({ fieldTypes, prepared, target, writeMode }) {
      const { preview } = prepared
      const into: ExecuteDataImportPayload['target'] =
        target.kind === 'existingTable'
          ? { kind: 'existingTable', documentId: target.documentId, tableId: target.table.id }
          : { kind: 'newTable', documentId: target.documentId, tableTitle: target.tableTitle }
      const request: ExecuteDataImportPayload = {
        importToken: preview.importToken,
        // The sheet the person saw, not the workbook's first.
        ...(preview.selectedSheet ? { sheet: preview.selectedSheet } : {}),
        target: into,
        writeMode: target.kind === 'newTable' ? 'append' : writeMode,
        schemaMode: await schemaModeOf(source, into, writeMode),
        fieldOverrides: preview.fields.map((field, index) => ({
          index: field.index,
          title: field.title,
          kind: fieldTypes[index] || field.kind,
          options: field.options,
        })),
      }
      const result = await source.command<DataImportResult>('file.runImport', { ...request, ...(await bytesOf(prepared.file)) })
      return { result }
    },
  }
}
