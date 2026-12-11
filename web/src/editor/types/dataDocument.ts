import type { ApiTimestamp } from './base'
import type { AnyAIConfig } from './aiConfig'
import type { FilterGroup } from './tableFilter'

export type DataFieldType =
  | 'text'
  | 'longText'
  | 'number'
  | 'date'
  | 'datetime'
  | 'singleSelect'
  | 'multiSelect'
  | 'checkbox'
  | 'url'
  | 'attachment'
  | 'documentLink'
  | 'formula'
  | 'rating'
  | 'user'
  | 'linkToRecord'
  | 'lookup'
  | 'rollup'
  | 'button'
  | 'createdTime'
  | 'lastModifiedTime'
  | 'createdBy'
  | 'lastModifiedBy'
  | 'autoNumber'

export type DataViewType = 'grid' | 'kanban' | 'calendar' | 'gallery'

export type DataDateFormat =
  | 'yearMonthDaySlash'
  | 'yearMonthDayTimeSlash'
  | 'yearMonthDayTimeZoneSlash'
  | 'yearMonthDayDash'
  | 'yearMonthDayTimeDash'
  | 'yearMonthDayTimeZoneDash'
  | 'monthDayDash'
  | 'monthDayYearSlash'
  | 'dayMonthYearSlash'

export type DataFieldOptions = {
  choices?: string[]
  dateFormat?: DataDateFormat
  [key: string]: unknown
}

export type RatingOptions = {
  max?: number
  icon?: 'star' | 'heart' | 'thumbs'
}

export type LinkOptions = {
  targetTable: number
  allowMultiple?: boolean
  symmetricField?: number | null
}

export type LookupAggregation = 'list' | 'concatenate'

export type LookupOptions = {
  linkField: number
  targetField: number
  multiValueMode?: LookupAggregation
}

export type RollupAggregation =
  | 'sum'
  | 'average'
  | 'count'
  | 'maximum'
  | 'minimum'
  | 'and'
  | 'or'
  | 'concatenate'

export type RollupOptions = {
  linkField: number
  targetField: number
  aggregation: RollupAggregation
}

export type ButtonAction =
  | { kind: 'openUrl'; url: string }
  | { kind: 'runWorkflow'; workflowId: number }

export type ButtonOptions = {
  label: string
  action: ButtonAction
}

export type AutoNumberOptions = {
  format?: 'plain' | 'prefixed'
  prefix?: string
  startAt?: number
}

export type UserOptions = {
  allowMultiple?: boolean
}

export type LinkRef = {
  rowKey: string
  display: string
}

export type LinkValue = LinkRef[]

export type UserRef = {
  id: string
  name: string
  avatar?: string
}

export type UserValue = UserRef[]

export type DataField = {
  id: number
  userId: number
  documentId: number
  tableId: number
  name: string
  title: string
  kind: DataFieldType
  required: boolean
  unique: boolean
  readonly: boolean
  isPrimary: boolean
  order: number
  options?: DataFieldOptions | null
  link_config?: LinkOptions | null
  lookup_config?: LookupOptions | null
  rollup_config?: RollupOptions | null
  formula?: string
  aiConfig?: AnyAIConfig | null
  meta?: Record<string, unknown> | null
  createdAt: ApiTimestamp
  updatedAt: ApiTimestamp
}

export type DataView = {
  id: number
  userId: number
  documentId: number
  tableId: number
  title: string
  kind: DataViewType
  order: number
  locked: boolean
  config?: DataViewConfig | null
  createdAt: ApiTimestamp
  updatedAt: ApiTimestamp
}

export type DataTable = {
  id: number
  userId: number
  documentId: number
  name: string
  title: string
  description: string
  order: number
  primaryField?: number
  meta?: Record<string, unknown> | null
  fields?: DataField[]
  views?: DataView[]
  createdAt: ApiTimestamp
  updatedAt: ApiTimestamp
}

export type DashboardWidgetType = 'metric' | 'bar' | 'line' | 'pie' | 'table'

export type DashboardQueryFilter = {
  fieldName: string
  operator: 'is' | 'isNot' | 'isEmpty' | 'isNotEmpty'
  value?: DataRecordValue
}

export type DashboardQuery = {
  aggregation: 'count' | 'countTrue'
  fieldName?: string
  groupByFieldName?: string
  filters?: DashboardQueryFilter[]
  columns?: string[]
  limit?: number
}

export type DashboardLayoutItem = {
  widgetId: string
  x: number
  y: number
  width: number
  height: number
  minWidth?: number
  minHeight?: number
}

export type DataDashboardWidget = {
  id: string
  title: string
  description?: string
  kind: DashboardWidgetType
  query: DashboardQuery
  config?: {
    valueLabel?: string
    /** One of the kit's tones: green, blue, yellow, red, purple or gray. */
    color?: { preset: string }
    categoryOrder?: string[]
  }
}

export type DataDashboard = {
  id: string
  title: string
  order: number
  sourceTable: number
  layout: DashboardLayoutItem[]
  widgets: DataDashboardWidget[]
}

export type DataDashboardSeed = Omit<DataDashboard, 'sourceTable'> & {
  sourceTableName: string
}

export type DataDocument = {
  id: number
  userId: number
  workspaceRoot: string
  path: string
  title: string
  description: string
  icon: string
  /** The document's colour, `{ preset: '<tone>' }`; left out when it has none. */
  color?: { preset: string }
  meta?: Record<string, unknown> | null
  tables?: DataTable[]
  /** Dashboard summaries (id, title, order) — the dashboards themselves live in the file;
   * read and write them with the data source's `dashboards`. */
  dashboards?: { id: string; title: string; order: number }[]
  createdAt: ApiTimestamp
  updatedAt: ApiTimestamp
}

export type DataAttachment = {
  name: string
  url: string
  mimeType?: string
  sizeBytes?: number
  assetId?: string
  sha256?: string
  workspacePath?: string
}

export type DataRecordValue =
  | string
  | number
  | boolean
  | string[]
  | number[]
  | DataAttachment
  | DataAttachment[]
  | LinkValue
  | UserValue
  | null

export type DataRecord = {
  id: number
  userId: number
  documentId: number
  tableId: number
  rowKey: string
  order: number
  values: Record<string, DataRecordValue>
  autoNumber?: number | null
  createdBy?: string
  updated_by?: string
  createdAt: ApiTimestamp
  updatedAt: ApiTimestamp
}

export type DataListResponse<T> = {
  items: T[]
  total: number
  offset?: number
  limit?: number
}

export type DataFieldSeed = {
  title: string
  name?: string
  kind: DataFieldType
  primary?: boolean
  required?: boolean
  readonly?: boolean
  options?: DataFieldOptions | null
  formula?: string
}

export type DataViewSeed = {
  title: string
  kind: DataViewType
  config?: Record<string, unknown> | null
}

export type DataTableSeed = {
  title: string
  name?: string
  description?: string
  fields?: DataFieldSeed[]
  views?: DataViewSeed[]
  /** A blank table a person starts: the engine gives it its empty records to type into, in the same step. */
  blank?: boolean
}

export type CreateDataDocumentPayload = {
  title: string
  description?: string
  workspaceRoot?: string
  path?: string
  icon?: string
  color?: { preset: string }
  meta?: Record<string, unknown> | null
  tables?: DataTableSeed[]
}

export type CreateDataTablePayload = DataTableSeed

export type CreateDataFieldPayload = {
  title: string
  name?: string
  kind: DataFieldType
  required?: boolean
  readonly?: boolean
  isPrimary?: boolean
  options?: DataFieldOptions | null
  link_config?: LinkOptions | null
  lookup_config?: LookupOptions | null
  rollup_config?: RollupOptions | null
  formula?: string
  meta?: Record<string, unknown> | null
  order?: number
}

export type RecordHistoryEntry = {
  id: number
  documentId: number
  tableId: number
  recordId: number
  fieldId?: number
  action: 'create' | 'update' | 'delete' | 'duplicate' | 'link' | 'unlink'
  before?: DataRecordValue | Record<string, DataRecordValue>
  after?: DataRecordValue | Record<string, DataRecordValue>
  actor?: string
  createdAt: ApiTimestamp
}

/**
 * A page of a record's history; `kept` false when the host keeps no history of the document, so
 * only this session's changes can be told.
 */
export type RecordHistoryResponse = DataListResponse<RecordHistoryEntry> & { kept?: boolean }

export type LinkCandidate = {
  rowKey: string
  display: string
}

export type LinkCandidatesResponse = {
  items: LinkCandidate[]
}

export type UpsertRecordLinksPayload = {
  fieldId: number
  targetRowKeys: string[]
}

export type CreateDataViewPayload = {
  title: string
  kind: DataViewType
  config?: Record<string, unknown> | null
}

export type InferDataDocumentSchemaResponse = {
  title: string
  tables: DataTableSeed[]
}

export type SortDirection = 'ascending' | 'descending'

export type SortItem = {
  fieldId: number
  direction: SortDirection
}

export type GroupItem = {
  fieldId: number
  direction: SortDirection
}

/**
 * One of a view config's `sorts` or `groups` (the view's `Sort` and `Group` objects): its field by
 * name and, as the engine answers it, by id; the editor's carry their own `id`.
 */
export type ViewOrderingEntry = {
  id?: string
  fieldName?: string
  fieldId?: number
  direction: SortDirection
}

export type RowHeight = 'short' | 'medium' | 'tall' | 'extraTall'

export type ViewFieldLayout = {
  viewId: number
  fieldId: number
  hidden: boolean
  width: number
  position: number
  frozen: boolean
}

export type DataViewConfig = {
  filterTree?: FilterGroup | null
  sorts?: ViewOrderingEntry[]
  groups?: ViewOrderingEntry[]
  rowHeight?: RowHeight
  frozenColumnCount?: number
  hiddenFieldNames?: string[]
  coverFieldName?: string
  [key: string]: unknown
}

export type ViewSortsResponse = {
  items: SortItem[]
}

export type ViewGroupsResponse = {
  items: GroupItem[]
}

export type ViewFieldsResponse = {
  items: ViewFieldLayout[]
}

export type ViewFieldPatchPayload = {
  hidden?: boolean
  width?: number
  position?: number
  frozen?: boolean
}

export type ViewConfigPatchPayload = {
  rowHeight?: RowHeight | null
  frozenColumnCount?: number
}

export type BulkDeleteRecordsPayload = {
  rowKeys: string[]
}

export type BulkCopyRecordsPayload = {
  rowKeys: string[]
  targetPosition?: number
}

export type BulkDeleteRecordsResult = {
  deletedCount: number
  missingKeys: string[]
}

export type BulkCopyRecordsResult = {
  copiedCount: number
  newRowKeys: string[]
}

/** POST .../records/{recordId}/fields/{fieldId}/ai/run: the record with the generated value. */
export type RunDataAIFieldCellResponse = {
  record: DataRecord
  field: DataField
  state?: Record<string, unknown>
}

/** POST .../fields/{fieldId}/ai/run: one AI field run over several records. */
export type RunDataAIFieldBatchResponse = {
  items: Array<{ record: DataRecord; state?: Record<string, unknown> }>
  field: DataField
  accepted: number
  completed: number
  failed: number
  errors?: Array<{ recordId: number; message: string }>
  limit: number
}
