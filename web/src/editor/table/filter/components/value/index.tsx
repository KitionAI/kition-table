import type { DataField } from '../../../../types/dataDocument'
import type { FilterOperator, FilterValue } from '../../types'
import { ValueCheckbox } from './ValueCheckbox'
import { ValueDate } from './ValueDate'
import { ValueMultiSelect } from './ValueMultiSelect'
import { ValueNumber } from './ValueNumber'
import { ValueSingleSelect } from './ValueSingleSelect'
import { ValueText } from './ValueText'
import { ValueUser } from './ValueUser'

const EMPTY_OPERATORS: FilterOperator[] = ['isEmpty', 'isNotEmpty']

export function FilterValueEditor({
  field,
  operator,
  value,
  onChange,
}: {
  field: DataField | undefined
  operator: FilterOperator
  value: FilterValue
  onChange: (next: FilterValue) => void
}) {
  if (!field) return null
  if (EMPTY_OPERATORS.includes(operator)) return null
  if (field.kind === 'attachment') return null
  switch (field.kind) {
    case 'text':
    case 'longText':
    case 'url':
      return <ValueText operator={operator} value={value} onChange={onChange} />
    case 'number':
    case 'rating':
    case 'autoNumber':
      return <ValueNumber value={value} onChange={onChange} />
    case 'date':
    case 'datetime':
    case 'createdTime':
    case 'lastModifiedTime':
      return <ValueDate value={value} onChange={onChange} />
    case 'checkbox':
      return <ValueCheckbox value={value} onChange={onChange} />
    case 'singleSelect':
      if (operator === 'isAnyOf' || operator === 'isNoneOf') {
        return <ValueMultiSelect field={field} value={value} onChange={onChange} />
      }
      return <ValueSingleSelect field={field} value={value} onChange={onChange} />
    case 'multiSelect':
      return <ValueMultiSelect field={field} value={value} onChange={onChange} />
    case 'user':
    case 'createdBy':
    case 'lastModifiedBy':
      return <ValueUser multi={operator === 'isAnyOf' || operator === 'isNoneOf'} value={value} onChange={onChange} />
    default:
      return null
  }
}
