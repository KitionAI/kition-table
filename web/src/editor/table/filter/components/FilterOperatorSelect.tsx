import { useTranslation } from 'react-i18next'
import { MenuSelect } from '@kition/tessera/ui'
import type { DataField } from '../../../types/dataDocument'
import { getOperatorLabelKey, getOperatorsForField } from '../operators'
import type { FilterOperator } from '../types'

/** The condition's operator, those the field's type takes: a Tessera MenuSelect. */
export function FilterOperatorSelect({
  field,
  value,
  onChange,
}: {
  field: DataField | undefined
  value: FilterOperator
  onChange: (next: FilterOperator) => void
}) {
  const { t } = useTranslation('table')
  const operators = field ? getOperatorsForField(field) : []
  const disabled = !field || operators.length === 0

  return (
    <div className="data-inline-filter-cell">
      <MenuSelect<FilterOperator>
        className="data-inline-filter-cell-button"
        width="100%"
        disabled={disabled}
        value={value}
        // With no field yet the button still names the operator the condition holds.
        options={(operators.includes(value) ? operators : [value, ...operators]).map((op) => ({ value: op, label: t(getOperatorLabelKey(op)) }))}
        label={t('filter.operatorLabel')}
        onChange={onChange}
      />
    </div>
  )
}
