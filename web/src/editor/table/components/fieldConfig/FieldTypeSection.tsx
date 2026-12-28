import { useTranslation } from 'react-i18next'
import { fieldIconComponent, fieldTypes } from '../../lib/tableEditorShared'
import type { DataFieldType } from '../../../types/dataDocument'
import { Select } from '@kition/base/editor'

const SUBTITLE_KEYS: Partial<Record<DataFieldType, string>> = {
  attachment: 'fieldTypeSubtitles.attachment',
  text: 'fieldTypeSubtitles.text',
  longText: 'fieldTypeSubtitles.longText',
  number: 'fieldTypeSubtitles.number',
  singleSelect: 'fieldTypeSubtitles.singleSelect',
  multiSelect: 'fieldTypeSubtitles.multiSelect',
  date: 'fieldTypeSubtitles.date',
  formula: 'fieldTypeSubtitles.formula',
}

export function FieldTypeSection({
  type,
  onChange,
}: {
  type: DataFieldType
  onChange: (next: DataFieldType) => void
}) {
  const { t } = useTranslation('table')
  const subtitleKey = SUBTITLE_KEYS[type]
  return (
    <div className="flex flex-col gap-2">
      <span className="text-sm font-medium">{t('fieldConfig.type')}</span>
      {/* The type's icon before its name, as the field list and the column headers draw it. */}
      <Select size="lg" value={type} prefix={<TypeIcon type={type} />} onChange={(event) => onChange(event.target.value as DataFieldType)}>
        {fieldTypes.map((ft) => (
          <option key={ft.value} value={ft.value}>{t(ft.labelKey)}</option>
        ))}
      </Select>
      {subtitleKey ? (
        <p className="text-xs leading-relaxed text-muted-foreground">{t(subtitleKey)}</p>
      ) : null}
    </div>
  )
}

function TypeIcon({ type }: { type: DataFieldType }) {
  const Icon = fieldIconComponent({ kind: type } as Parameters<typeof fieldIconComponent>[0])
  return <Icon className="size-4" />
}
