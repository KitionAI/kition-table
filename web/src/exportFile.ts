/**
 * Export (CSV, Markdown; KitCommon CM-F): the editor frame's export dialog (File ▸ Export…, the top
 * bar's export button, Mod+Shift+E) runs `exportTables`, which asks the engine for each table's file
 * as base64 (`file.export`); the frame writes the files beside the document through the host
 * (`host/write` mode `export`, Kit UI protocol), which never replaces a file, and names what it wrote.
 */

/** The formats `kit.json` `exports` declares. */
export type TableExportFormat = 'csv' | 'md'

export const EXPORT_COMMAND = 'file.export'

/** What `file.export` answers. */
export type ExportAnswer = { format: string; extension: string; mime: string; name: string; tableId: number; bytes: number; data: string }

/** Runs an engine command and answers its JSON, or throws the engine's error. */
export type RunCommand = (command: string, params: Record<string, unknown>) => Promise<string>

/** The suggested stem for the dialog and its output files. */
export function exportBaseName(documentPath: string, documentName: string, table?: string | null): string {
  const own = documentName || documentPath.slice(documentPath.lastIndexOf('/') + 1)
  const clean = (text: string) => text.replace(/[\\/:*?"<>|]/g, '_').trim()
  const stem = clean(own.replace(/\.[^.]+$/, '')) || 'Table'
  const part = table ? clean(table) : ''
  return part ? `${stem} - ${part}` : stem
}

/** The suggested output path beside the document. */
export function exportPath(documentPath: string, documentName: string, extension: string, table?: string | null): string {
  const folder = documentPath.slice(0, documentPath.lastIndexOf('/') + 1)
  return `${folder}${exportBaseName(documentPath, documentName, table)}.${extension}`
}

/** The file's bytes from the engine's base64. */
export function decodeBase64(text: string): Uint8Array {
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index)
  return bytes
}

/** The UTF-8 mark a CSV file starts with: without it Excel on Windows reads the text in the computer's own encoding. */
const UTF8_MARK = [0xef, 0xbb, 0xbf]

/** The bytes of the file a person gets: the engine's, a CSV file marked as UTF-8. */
function fileBytes(answer: ExportAnswer): Uint8Array {
  const bytes = decodeBase64(answer.data)
  if (answer.extension !== 'csv') return bytes
  const marked = new Uint8Array(UTF8_MARK.length + bytes.length)
  marked.set(UTF8_MARK)
  marked.set(bytes, UTF8_MARK.length)
  return marked
}

/** Checks the engine's answer: the format asked for, with its bytes. */
export function parseAnswer(text: string | null, format: TableExportFormat): ExportAnswer {
  const answer = (text ? JSON.parse(text) : null) as Partial<ExportAnswer> | null
  if (!answer || typeof answer.data !== 'string' || answer.extension !== format) {
    throw new Error(`the engine answered no ${format === 'md' ? 'Markdown' : 'CSV'} file`)
  }
  return answer as ExportAnswer
}

/**
 * Whether the export dialog's scope writes more than one file (one a table): "All tables" in a
 * document of several. The frame's Choose… then asks the host for a folder, not a file.
 */
export function exportsSeveralFiles(scope: string | undefined, documentTables: number): boolean {
  return scope === 'all' && documentTables > 1
}

/** One file an export made, as the editor frame's export writes it beside the document. */
export type TableExportFile = { name: string; bytes: Uint8Array; mime: string }

/**
 * Exports tables, one file each (the export dialog's "This table" or "All tables"): runs
 * `file.export` once per table (`run`, which throws the engine's error) and answers the files,
 * named after the document; a document of several tables names the table in each file's name.
 * The editor frame writes them beside the document through the host and says what it wrote.
 */
export async function exportTables(
  run: RunCommand,
  document: { path: string; name: string },
  format: TableExportFormat,
  tables: ReadonlyArray<{ id: number; title: string }>,
  documentTables: number,
  signal?: AbortSignal,
): Promise<TableExportFile[]> {
  const files: TableExportFile[] = []
  for (const table of tables) {
    signal?.throwIfAborted()
    const result = await run(EXPORT_COMMAND, { format, tableId: table.id })
    signal?.throwIfAborted()
    const answer = parseAnswer(result, format)
    const path = exportPath(document.path, document.name, answer.extension, documentTables > 1 ? table.title : null)
    files.push({ name: path.slice(path.lastIndexOf('/') + 1), bytes: fileBytes(answer), mime: answer.mime })
  }
  return files
}
