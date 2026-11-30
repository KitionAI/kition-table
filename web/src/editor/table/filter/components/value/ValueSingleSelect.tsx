import { useTranslation } from 'react-i18next'
import { MenuSelect } from '@kition/tessera/ui'
import type { DataField } from '../../../../types/dataDocument'
import type { FilterValue } from '../../types'
import { readChoices } from './choices'

/** One of a select field's options: a Tessera MenuSelect, each option with the tint the grid draws it in. */
export function ValueSingleSelect({
  field,
  value,
  onChange,
}: {
  field: DataField
  value: FilterValue
  onChange: (next: FilterValue) => void
}) {
  const { t } = useTranslation('table')
  const choices = readChoices(field)
  const selected = choices.find((c) => c.name === value) || null

  return (
    <div className="data-inline-filter-value">
      <MenuSelect
        className="data-inline-filter-cell-button"
        width="100%"
        value={selected ? selected.name : null}
        placeholder={t('filter.chooseOption')}
        label={t('filter.valueLabel')}
        options={choices.map((c) => ({ value: c.name, label: c.name, color: c.color || undefined }))}
        emptyText={t('filter.noOptions')}
        onChange={(name) => onChange(name)}
      />
    </div>
  )
}
