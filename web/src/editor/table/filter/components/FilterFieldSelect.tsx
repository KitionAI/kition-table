import { useTranslation } from 'react-i18next'
import { MenuSelect } from '@kition/tessera/ui'
import type { DataField } from '../../../types/dataDocument'
import { fieldIconComponent } from '../../lib/tableEditorShared'
import { isFieldFilterable } from '../operators'

/** The condition's field: a Tessera MenuSelect, each field with its type's icon. */
export function FilterFieldSelect({
  fields,
  value,
  onChange,
}: {
  fields: DataField[]
  value: string
  onChange: (next: string) => void
}) {
  const { t } = useTranslation('table')
  const filterable = fields.filter(isFieldFilterable)
  const selected = fields.find((f) => f.name === value)
  // A condition on a field that can no longer be filtered still shows it.
  const listed = selected && !filterable.includes(selected) ? [selected, ...filterable] : filterable

  return (
    <div className="data-inline-filter-cell">
      <MenuSelect
        className="data-inline-filter-cell-button"
        width="100%"
        value={selected ? selected.name : null}
        placeholder={t('filter.chooseField')}
        label={t('filter.fieldLabel')}
        options={listed.map((field) => ({ value: field.name, label: field.title, icon: fieldIconComponent(field) }))}
        emptyText={t('filter.noFilterableFields')}
        onChange={onChange}
      />
    </div>
  )
}
