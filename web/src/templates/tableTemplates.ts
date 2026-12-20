/**
 * The shape addTemplateToDocument (addTemplate.ts) takes for a starter table. The kit ships no
 * template catalog: under KitTemplates 1.0 a template is a document the host keeps, made into a new
 * document by template.instantiate.
 */
import type {
  DataDashboardSeed,
  DataFieldSeed,
  DataRecordValue,
  DataViewSeed,
} from '../editor'
import type { AnyAIConfig } from '../editor'

export type TableTemplateCategory =
  | 'recommended'
  | 'ai-workflows'
  | 'business'
  | 'projects'

type TableTemplateAIConfigFor<Config extends AnyAIConfig> =
  Config extends { sourceField: number }
    ? Omit<Config, 'sourceField'> & { sourceFieldTitle: string }
    : Omit<Config, 'sourceField'> & { sourceFieldTitle?: string }

export type TableTemplateAIFieldConfig = AnyAIConfig extends infer Config
  ? Config extends AnyAIConfig
    ? TableTemplateAIConfigFor<Config>
    : never
  : never

export type TableTemplateField = DataFieldSeed & {
  aiConfig?: TableTemplateAIFieldConfig
}

export type TableTemplateAssetReference = {
  assetIds: string[]
}

export type TableTemplateRecordValue = DataRecordValue | TableTemplateAssetReference

export type TableTemplateViewFieldLayout = {
  fieldTitle: string
  hidden?: boolean
  width?: number
  position?: number
  frozen?: boolean
}

export type TableTemplateView = DataViewSeed & {
  hiddenFieldTitles?: string[]
  fieldLayouts?: TableTemplateViewFieldLayout[]
}

export type TableTemplateTable = {
  title: string
  description: string
  fields: TableTemplateField[]
  views: TableTemplateView[]
  records: Array<Record<string, TableTemplateRecordValue>>
}

export type TableTemplateResourceKind = 'dashboard' | 'table'

export type TableTemplateResource = {
  id: string
  kind: TableTemplateResourceKind
  title: string
  description: string
  tableTitle?: string
}

export type TableTemplateSnapshot = {
  version: number
  includeData: boolean
  defaultResourceId: string
  resources: TableTemplateResource[]
}

export type TableTemplateDefinition = {
  id: string
  title: string
  description: string
  documentDescription: string
  coverImage: string
  icon: string
  color: string
  categories?: TableTemplateCategory[]
  snapshot: TableTemplateSnapshot
  tables: TableTemplateTable[]
  dashboards?: DataDashboardSeed[]
  /** The manifest of the images its records hold (`templates/<id>/manifest.json` in this package). */
  assetManifestPath?: string
}
