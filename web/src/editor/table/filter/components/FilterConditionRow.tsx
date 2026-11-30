import { TrashIcon as Trash2 } from '@kition/tessera/icons/react'
import { useTranslation } from 'react-i18next'
import { IconButton } from '@kition/sdk/editor'
import type { DataField } from '../../../types/dataDocument'
import { coerceConditionOnChange } from '../coerce'
import type { FilterCondition } from '../types'
import { FilterFieldSelect } from './FilterFieldSelect'
import { FilterOperatorSelect } from './FilterOperatorSelect'
import { FilterValueEditor } from './value'

export function FilterConditionRow({
  fields,
  condition,
  onUpdate,
  onRemove,
}: {
  fields: DataField[]
  condition: FilterCondition
  onUpdate: (next: FilterCondition) => void
  onRemove: () => void
}) {
  const { t } = useTranslation('table')
  const field = fields.find((f) => f.name === condition.field_name)
  return (
    <div className="data-inline-filter-condition">
      <FilterFieldSelect
        fields={fields}
        value={condition.field_name}
        onChange={(name) => onUpdate(coerceConditionOnChange(condition, { field_name: name }, fields))}
      />
      <FilterOperatorSelect
        field={field}
        value={condition.operator}
        onChange={(op) => onUpdate(coerceConditionOnChange(condition, { operator: op }, fields))}
      />
      <div className="data-inline-filter-value">
        <FilterValueEditor
          field={field}
          operator={condition.operator}
          value={condition.value}
          onChange={(v) => onUpdate(coerceConditionOnChange(condition, { value: v }, fields))}
        />
      </div>
      <IconButton icon={Trash2} label={t('filter.removeCondition')} size="xs" onClick={onRemove} />
    </div>
  )
}
