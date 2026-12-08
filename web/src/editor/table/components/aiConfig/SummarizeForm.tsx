import { useTranslation } from 'react-i18next'
import { Checkbox } from '@kition/sdk/editor'
import { NumberInput } from '@kition/tessera/ui'
import type { DataField } from '../../../types/dataDocument'
import type { TextAIConfig } from '../../../types/aiConfig'
import { SourceFieldPicker } from './sourceFieldPicker'

type SummarizeConfig = Extract<TextAIConfig, { type: 'summarize' }>

export function SummarizeForm({
  fields,
  currentFieldId,
  value,
  onChange,
}: {
  fields: DataField[]
  currentFieldId: number
  value: SummarizeConfig
  onChange: (next: SummarizeConfig) => void
}) {
  const { t } = useTranslation('table')
  return (
    <div className="data-inline-ai-config-form">
      <label>
        <span>{t('aiConfig.sourceField')}</span>
        <SourceFieldPicker
          fields={fields}
          currentFieldId={currentFieldId}
          value={value.sourceFieldId}
          onChange={(id) => onChange({ ...value, sourceFieldId: id })}
        />
      </label>
      <label>
        <span>{t('aiConfig.maxWords')}</span>
        <NumberInput
          aria-label={t('aiConfig.maxWords')}
          min={10}
          value={value.maxWords ?? null}
          onChange={(next) => onChange({ ...value, maxWords: next !== null && next > 0 ? next : undefined })}
        />
      </label>
      <Checkbox
        className="data-inline-ai-config-checkbox"
        checked={value.autoUpdate}
        onChange={(checked) => onChange({ ...value, autoUpdate: checked })}
        label={t('aiConfig.autoRegenerateSource')}
      />
    </div>
  )
}
