import type { TFunction } from 'i18next'
import type { DataRecordValue, DataViewSeed } from '../editor'

import type {
  TableTemplateCategory,
  TableTemplateDefinition,
  TableTemplateField,
} from './tableTemplates'

type OperationalTemplateInput = {
  id: string
  title: string
  description: string
  categories: TableTemplateCategory[]
  icon: string
  color: string
  tableTitle: string
  fields: TableTemplateField[]
  records: Array<Record<string, DataRecordValue>>
  views?: DataViewSeed[]
}

const gridView: DataViewSeed = { title: 'Grid', kind: 'grid' }

function operationalTemplate(input: OperationalTemplateInput): TableTemplateDefinition {
  const resourceId = `${input.id}-table`
  return {
    id: input.id,
    title: input.title,
    description: input.description,
    documentDescription: input.description,
    coverImage: `templates/table-covers/${input.id}.webp`,
    icon: input.icon,
    color: input.color,
    categories: input.categories,
    snapshot: {
      version: 1,
      includeData: true,
      defaultResourceId: resourceId,
      resources: [{
        id: resourceId,
        kind: 'table',
        title: input.tableTitle,
        description: input.description,
        tableTitle: input.tableTitle,
      }],
    },
    tables: [{
      title: input.tableTitle,
      description: input.description,
      fields: input.fields,
      views: input.views || [gridView],
      records: input.records,
    }],
  }
}

export function getOperationalTemplates(t: TFunction<'table'>): TableTemplateDefinition[] {
  return [
    operationalTemplate({
      id: 'business-analytics-dashboard',
      title: t('templateLibrary.templates.businessAnalyticsDashboard.title'),
      description: t('templateLibrary.templates.businessAnalyticsDashboard.description'),
      categories: ['business'],
      icon: 'chart-no-axes-combined',
      color: 'sky',
      tableTitle: 'Business Metrics',
      fields: [
        { title: 'Period', kind: 'text', primary: true },
        { title: 'Revenue', kind: 'number' },
        { title: 'Cost', kind: 'number' },
        { title: 'Gross margin', kind: 'number' },
        { title: 'Cash collected', kind: 'number' },
        { title: 'Open receivables', kind: 'number' },
        { title: 'Owner', kind: 'text' },
      ],
      records: [
        { Period: '2026 Q1', Revenue: 480000, Cost: 292000, 'Gross margin': 39.2, 'Cash collected': 451000, 'Open receivables': 29000, Owner: 'Finance' },
        { Period: '2026 Q2', Revenue: 552000, Cost: 318000, 'Gross margin': 42.4, 'Cash collected': 519000, 'Open receivables': 33000, Owner: 'Finance' },
        { Period: '2026 Q3 Forecast', Revenue: 621000, Cost: 354000, 'Gross margin': 43.0, 'Cash collected': 570000, 'Open receivables': 51000, Owner: 'Operations' },
      ],
    }),
    operationalTemplate({
      id: 'project-gantt',
      title: t('templateLibrary.templates.projectGantt.title'),
      description: t('templateLibrary.templates.projectGantt.description'),
      categories: ['projects'],
      icon: 'gantt-chart',
      color: 'violet',
      tableTitle: 'Project Plan',
      fields: [
        { title: 'Task', kind: 'text', primary: true },
        { title: 'Workstream', kind: 'singleSelect', options: { choices: ['Design', 'Engineering', 'Launch', 'Research'] } },
        { title: 'Owner', kind: 'text' },
        { title: 'Start date', kind: 'date' },
        { title: 'End date', kind: 'date' },
        { title: 'Progress', kind: 'number' },
        { title: 'Status', kind: 'singleSelect', options: { choices: ['Not started', 'In progress', 'Blocked', 'Done'] } },
        { title: 'Dependency', kind: 'text' },
      ],
      views: [gridView, { title: 'Timeline', kind: 'calendar' }, { title: 'Status board', kind: 'kanban' }],
      records: [
        { Task: 'Customer research synthesis', Workstream: 'Research', Owner: 'Maya Chen', 'Start date': '2026-07-20', 'End date': '2026-07-29', Progress: 90, Status: 'In progress' },
        { Task: 'Interaction design', Workstream: 'Design', Owner: 'Sofia Rivera', 'Start date': '2026-07-27', 'End date': '2026-08-07', Progress: 35, Status: 'In progress', Dependency: 'Customer research synthesis' },
        { Task: 'Frontend implementation', Workstream: 'Engineering', Owner: 'Eli Brooks', 'Start date': '2026-08-03', 'End date': '2026-08-17', Progress: 0, Status: 'Not started', Dependency: 'Interaction design' },
      ],
    }),
  ]
}
