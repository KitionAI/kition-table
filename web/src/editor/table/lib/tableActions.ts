export const DATA_TABLE_ACTION_EVENT = 'kition:data-table-action'

export type TableAction =
  | 'rename'
  | 'duplicate'
  | 'import_csv'
  | 'copy_api'
  | 'share'
  | 'delete'

export type TableActionEventDetail = {
  documentPath: string
  action: TableAction
}
