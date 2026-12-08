import { useTranslation } from 'react-i18next'
import { Checkbox, Select } from '@kition/sdk/editor'
import type { DataField } from '../../../types/dataDocument'
import type { AnyAIConfig, AttachmentAIConfig, TextAIConfig } from '../../../types/aiConfig'
import { ImageGenerationForm } from './ImageGenerationForm'
import { ImageCustomizationForm } from './ImageCustomizationForm'
import { TextGenerationForm } from './TextGenerationForm'
import { SummarizeForm } from './SummarizeForm'
import { ExtractForm } from './ExtractForm'
import { TranslateForm } from './TranslateForm'
import { ClassifyForm } from './ClassifyForm'
import { CustomizeForm } from './CustomizeForm'
import { ModelPicker } from './modelPicker'

const ATTACHMENT_ACTIONS = [
  { value: 'imageGeneration', labelKey: 'aiConfig.actions.imageGeneration' },
  { value: 'imageCustomization', labelKey: 'aiConfig.actions.imageCustomization' },
] as const

const TEXT_ACTIONS = [
  { value: 'textGeneration', labelKey: 'aiConfig.actions.textGeneration' },
  { value: 'summarize', labelKey: 'aiConfig.actions.summarize' },
  { value: 'extract', labelKey: 'aiConfig.actions.extract' },
  { value: 'translate', labelKey: 'aiConfig.actions.translate' },
  { value: 'classify', labelKey: 'aiConfig.actions.classify' },
  { value: 'customize', labelKey: 'aiConfig.actions.customize' },
] as const

function isAttachmentField(field: DataField) {
  return field.kind === 'attachment'
}
function isTextField(field: DataField) {
  return field.kind === 'text' || field.kind === 'longText'
}

function defaultConfigFor(actionType: string, fields: DataField[], currentFieldId: number): AnyAIConfig | null {
  const firstOther = fields.find((field) => field.id !== currentFieldId)
  const firstOtherId = firstOther?.id ?? 1
  switch (actionType) {
    case 'imageGeneration':
      return { kind: 'imageGeneration', enabled: true, autoUpdate: false, sourceFieldId: firstOtherId, n: 1, quality: 'medium', aspectRatio: '1:1', resolution: '1K', imageUseCase: 'inlineIllustration' }
    case 'imageCustomization':
      return { kind: 'imageCustomization', enabled: true, autoUpdate: false, prompt: '', n: 1, quality: 'medium', aspectRatio: '1:1', resolution: '1K', imageUseCase: 'inlineIllustration' }
    case 'textGeneration':
      return { kind: 'textGeneration', enabled: true, autoUpdate: false, prompt: '' }
    case 'summarize':
      return { kind: 'summarize', enabled: true, autoUpdate: false, sourceFieldId: firstOtherId }
    case 'extract':
      return { kind: 'extract', enabled: true, autoUpdate: false, sourceFieldId: firstOtherId }
    case 'translate':
      return { kind: 'translate', enabled: true, autoUpdate: false, sourceFieldId: firstOtherId, targetLanguage: 'en' }
    case 'classify':
      return { kind: 'classify', enabled: true, autoUpdate: false, sourceFieldId: firstOtherId, categories: ['Category A', 'Category B'] }
    case 'customize':
      return { kind: 'customize', enabled: true, autoUpdate: false, prompt: '' }
    default:
      return null
  }
}

export function AIConfigPanel({
  field,
  fields,
  value,
  onChange,
  chrome = 'standalone',
}: {
  field: DataField
  fields: DataField[]
  value: AnyAIConfig | undefined
  onChange: (next: AnyAIConfig | undefined) => void
  chrome?: 'standalone' | 'embedded'
}) {
  const { t } = useTranslation('table')
  const isAttachment = isAttachmentField(field)
  const isText = isTextField(field)
  if (!isAttachment && !isText) return null

  const actions = isAttachment ? ATTACHMENT_ACTIONS : TEXT_ACTIONS
  const enabled = !!value?.enabled

  // For text actions, if the picked source field is an attachment we expect
  // image content — the AI field pipeline will pass images through as
  // input_image content parts in the runtime contract, which only
  // works when the runtime model can actually read images. So we filter the
  // model picker to vision-capable models and surface a hint so the user
  // doesn't pick a text-only model and quietly get empty extractions.
  const sourceFieldId = value && 'sourceFieldId' in value ? (value as { sourceFieldId?: number }).sourceFieldId : undefined
  const sourceField = typeof sourceFieldId === 'number' ? fields.find((item) => item.id === sourceFieldId) : undefined
  const isTextActionWithAttachmentSource = !!value
    && (value.kind === 'summarize' || value.kind === 'extract' || value.kind === 'translate' || value.kind === 'classify')
    && sourceField?.kind === 'attachment'
  const modelCapability: 'image' | 'vision' | 'text' = value?.kind === 'imageGeneration' || value?.kind === 'imageCustomization'
    ? 'image'
    : isTextActionWithAttachmentSource
      ? 'vision'
      : 'text'

  const body = enabled && value ? (
    <div className="data-inline-ai-config-fields">
      <label>
        <span>{t('aiConfig.action')}</span>
        <Select
          aria-label={t('aiConfig.action')}
          value={value.kind}
          onChange={(event) => {
            const next = defaultConfigFor(event.target.value, fields, field.id)
            if (next) onChange(next)
          }}
        >
          {actions.map((action) => (
            <option key={action.value} value={action.value}>{t(action.labelKey)}</option>
          ))}
        </Select>
      </label>

      {value.kind === 'imageGeneration' && (
        <ImageGenerationForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: AttachmentAIConfig) => void}
        />
      )}
      {value.kind === 'imageCustomization' && (
        <ImageCustomizationForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: AttachmentAIConfig) => void}
        />
      )}
      {value.kind === 'textGeneration' && (
        <TextGenerationForm value={value} onChange={onChange as (v: TextAIConfig) => void} />
      )}
      {value.kind === 'summarize' && (
        <SummarizeForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: TextAIConfig) => void}
        />
      )}
      {value.kind === 'extract' && (
        <ExtractForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: TextAIConfig) => void}
        />
      )}
      {value.kind === 'translate' && (
        <TranslateForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: TextAIConfig) => void}
        />
      )}
      {value.kind === 'classify' && (
        <ClassifyForm
          fields={fields}
          currentFieldId={field.id}
          value={value}
          onChange={onChange as (v: TextAIConfig) => void}
        />
      )}
      {value.kind === 'customize' && (
        <CustomizeForm value={value} onChange={onChange as (v: TextAIConfig) => void} />
      )}

      <label>
        <span>{t('aiConfig.runtimeModelOverride')}</span>
        <ModelPicker
          value={value.runtimeModel}
          capability={modelCapability}
          onChange={(model) => onChange({ ...value, runtimeModel: model })}
        />
      </label>
      {isTextActionWithAttachmentSource && (
        <p className="data-inline-ai-config-hint" role="note">
          {t('aiConfig.visionModelHint')}
        </p>
      )}
    </div>
  ) : null

  if (chrome === 'embedded') {
    if (!enabled) {
      return (
        <div className="data-inline-ai-config-fields">
          <label>
            <span>{t('aiConfig.action')}</span>
            <Select
              aria-label={t('aiConfig.action')}
              value=""
              onChange={(event) => {
                const next = defaultConfigFor(event.target.value, fields, field.id)
                if (next) onChange(next)
              }}
            >
              <option value="" disabled>
                {t('aiConfig.chooseAction')}
              </option>
              {actions.map((action) => (
                <option key={action.value} value={action.value}>{t(action.labelKey)}</option>
              ))}
            </Select>
          </label>
        </div>
      )
    }
    return body
  }

  return (
    <div>
      <header>
        <strong>{t('aiConfig.title')}</strong>
        <Checkbox
          className="data-inline-ai-config-checkbox"
          aria-label={t('aiConfig.enable')}
          checked={enabled}
          onChange={(checked) => {
            if (checked) {
              const next = defaultConfigFor(actions[0].value, fields, field.id)
              if (next) onChange(next)
            } else if (value) {
              onChange({ ...value, enabled: false })
            }
          }}
          label={t('aiConfig.enable')}
        />
      </header>
      {body}
    </div>
  )
}
