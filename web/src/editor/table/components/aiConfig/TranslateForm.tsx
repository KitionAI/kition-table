import { useTranslation } from 'react-i18next'
import { Checkbox, Select } from '@kition/sdk/editor'
import type { DataField } from '../../../types/dataDocument'
import type { TextAIConfig } from '../../../types/aiConfig'
import { SourceFieldPicker } from './sourceFieldPicker'

type TranslateConfig = Extract<TextAIConfig, { kind: 'translate' }>

const LANGUAGES = [
  { code: 'zh', labelKey: 'aiConfig.languages.zh' },
  { code: 'en', labelKey: 'aiConfig.languages.en' },
  { code: 'ja', labelKey: 'aiConfig.languages.ja' },
  { code: 'ko', labelKey: 'aiConfig.languages.ko' },
  { code: 'es', labelKey: 'aiConfig.languages.es' },
  { code: 'fr', labelKey: 'aiConfig.languages.fr' },
  { code: 'de', labelKey: 'aiConfig.languages.de' },
]

export function TranslateForm({
  fields,
  currentFieldId,
  value,
  onChange,
}: {
  fields: DataField[]
  currentFieldId: number
  value: TranslateConfig
  onChange: (next: TranslateConfig) => void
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
        <span>{t('aiConfig.targetLanguage')}</span>
        <Select
          aria-label={t('aiConfig.targetLanguage')}
          value={value.targetLanguage}
          onChange={(event) => onChange({ ...value, targetLanguage: event.target.value })}
        >
          {LANGUAGES.map((language) => (
            <option key={language.code} value={language.code}>{t(language.labelKey)}</option>
          ))}
        </Select>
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
