/* eslint-disable */
/**
 * The types of this kit's import contract, `data-import.schema.json` beside this file: the
 * requests and answers of `file.previewImport` and `file.runImport`. This kit owns the contract;
 * no script generates these types, so they are kept by hand: change both files together.
 */

export type DataImportFormat = "csv" | "tsv" | "xlsx" | "xlsm" | "xls" | "ods"

export type DataImportFieldType = "text" | "longText" | "number" | "date" | "datetime" | "singleSelect" | "multiSelect" | "checkbox" | "url"

export type DataImportSource = {
  kind: "workspace"
  workspacePath: string
} | {
  kind: "upload"
  uploadName: string
}

export type DataImportWarning = {
  code: string
  message: string
  severity: "info" | "warning" | "error"
  row?: number
  column?: number
}

export type DataImportField = {
  index: number
  title: string
  kind: DataImportFieldType
  nullable: boolean
  options?: Record<string, unknown>
  sampleValues: Array<string | number | boolean | null>
}

export type DataImportSheet = {
  name: string
  index: number
  hidden: boolean
  rowCount: number
  fieldCount: number
}

/** A sheet that cannot be imported, and why. */
export type DataImportUnreadSheet = {
  name: string
  message: string
}

export type DataImportPreviewRequest = {
  source: DataImportSource
  sheet?: string
}

export type DataImportPreviewResponse = {
  importToken: string
  expiresAt?: string
  source: DataImportSource
  filename?: string
  format: DataImportFormat
  encoding?: string
  delimiter?: string
  selectedSheet?: string
  rowCount: number
  fieldCount: number
  fields: DataImportField[]
  sampleRows: Array<Array<string | number | boolean | null>>
  warnings: DataImportWarning[]
  sheets: DataImportSheet[]
  /** Left out when every sheet can be imported. */
  unreadSheets?: DataImportUnreadSheet[]
}

export type DataImportTarget = {
  kind: "newDocument"
  path: string
  tableTitle: string
} | {
  kind: "newTable"
  documentId: number
  tableTitle: string
} | {
  kind: "existingTable"
  documentId: number
  tableId: number
}

export type DataImportFieldOverride = {
  index: number
  title: string
  kind: DataImportFieldType
  options?: Record<string, unknown>
}

export type DataImportExecuteRequest = {
  importToken: string
  /** The preview's `selectedSheet`; left out, a workbook's first visible sheet. */
  sheet?: string
  target: DataImportTarget
  writeMode: "replace" | "append" | "upsert"
  schemaMode: "auto" | "preserve" | "replace"
  uniqueBy?: string[]
  fieldOverrides?: DataImportFieldOverride[]
  idempotencyKey?: string
}

export type DataImportResult = {
  documentId?: number
  tableId?: number
  path?: string
  rowsTotal: number
  rowsCreated: number
  rowsUpdated: number
  rowsSkipped: number
  fieldsCreated: number
  fieldsUpdated: number
  warnings: DataImportWarning[]
}

export type DataImportJob = {
  id: string
  status: "queued" | "running" | "completed" | "failed" | "canceled"
  stage: "queued" | "parsing" | "validating" | "writing_schema" | "writing_records" | "finalizing" | "completed" | "failed" | "canceled"
  processed_rows: number
  total_rows: number
  result?: DataImportResult
  error?: {
    code: string
    message: string
  }
  createdAt: string
  updatedAt: string
}

/**
 * Public wire contract for previewing and importing CSV, TSV, and workbook (XLSX, XLSM, XLS, ODS) files into table documents.
 */
export type DataImportContract = DataImportPreviewRequest | DataImportPreviewResponse | DataImportExecuteRequest | DataImportJob
