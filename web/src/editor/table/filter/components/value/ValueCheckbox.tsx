import { useTranslation } from 'react-i18next'
import { Checkbox } from '@kition/base/editor'
import type { FilterValue } from '../../types'

export function ValueCheckbox({
  value,
  onChange,
}: {
  value: FilterValue
  onChange: (next: FilterValue) => void
}) {
  const { t } = useTranslation('table')
  const checked = value === true
  return (
    <Checkbox
      className="data-inline-filter-value-checkbox"
      checked={checked}
      onChange={(next) => onChange(next)}
      label={checked ? t('filter.checked') : t('filter.unchecked')}
    />
  )
}
