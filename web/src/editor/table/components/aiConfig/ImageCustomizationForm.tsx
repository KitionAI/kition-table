import { useTranslation } from 'react-i18next'
import { Checkbox, Select, Textarea } from '@kition/sdk/editor'
import { NumberInput } from '@kition/tessera/ui'
import type { DataField } from '../../../types/dataDocument'
import type { AttachmentAIConfig, DataFieldAIImageUseCase } from '../../../types/aiConfig'
import { MAX_AI_IMAGE_VARIANTS, useCaseSchema } from '../../../types/aiConfigSchemas'
import { SourceFieldPicker } from './sourceFieldPicker'

type ImageCustomizationConfig = Extract<AttachmentAIConfig, { type: 'image_customization' }>

const ASPECTS = ['1:1', '16:9', '9:16', '4:3', '3:4', '21:9', '2:3', '3:2'] as const
const RESOLUTIONS = ['1K', '2K', '4K'] as const
const QUALITIES = ['low', 'medium', 'high'] as const

const USE_CASES = useCaseSchema.options

export function ImageCustomizationForm({
  fields,
  currentFieldId,
  value,
  onChange,
}: {
  fields: DataField[]
  currentFieldId: number
  value: ImageCustomizationConfig
  onChange: (next: ImageCustomizationConfig) => void
}) {
  const { t } = useTranslation('table')
  function patch(partial: Partial<ImageCustomizationConfig>) {
    onChange({ ...value, ...partial })
  }
  return (
    <div className="data-inline-ai-config-form">
      <label>
        <span>{t('aiConfig.useCase')}</span>
        <Select
          aria-label={t('aiConfig.useCase')}
          value={value.image_use_case ?? 'inline_illustration'}
          onChange={(event) => patch({ image_use_case: event.target.value as DataFieldAIImageUseCase })}
        >
          {USE_CASES.map((option) => (
            <option key={option} value={option}>{t(`aiConfig.useCases.${option}`)}</option>
          ))}
        </Select>
      </label>
      <label>
        <span>{t('aiConfig.prompt')}</span>
        <Textarea
          aria-label={t('aiConfig.prompt')}
          rows={3}
          value={value.prompt}
          onChange={(event) => patch({ prompt: event.target.value })}
        />
      </label>
      <label>
        <span>{t('aiConfig.sourceImageField')}</span>
        <SourceFieldPicker
          fields={fields}
          currentFieldId={currentFieldId}
          value={value.source_field_id ?? null}
          onChange={(id) => patch({ source_field_id: id })}
        />
      </label>
      <label>
        <span>{t('aiConfig.aspectRatio')}</span>
        <Select
          aria-label={t('aiConfig.aspectRatio')}
          value={value.aspect_ratio}
          onChange={(event) => patch({ aspect_ratio: event.target.value as (typeof ASPECTS)[number] })}
        >
          {ASPECTS.map((option) => <option key={option} value={option}>{option}</option>)}
        </Select>
      </label>
      <label>
        <span>{t('aiConfig.resolution')}</span>
        <Select
          aria-label={t('aiConfig.resolution')}
          value={value.resolution}
          onChange={(event) => patch({ resolution: event.target.value as (typeof RESOLUTIONS)[number] })}
        >
          {RESOLUTIONS.map((option) => <option key={option} value={option}>{option}</option>)}
        </Select>
      </label>
      <label>
        <span>{t('aiConfig.quality')}</span>
        <Select
          aria-label={t('aiConfig.quality')}
          value={value.quality}
          onChange={(event) => patch({ quality: event.target.value as (typeof QUALITIES)[number] })}
        >
          {QUALITIES.map((option) => <option key={option} value={option}>{t(`aiConfig.qualities.${option}`)}</option>)}
        </Select>
      </label>
      <label>
        <span>{t('aiConfig.variants')}</span>
        <NumberInput
          aria-label={t('aiConfig.variants')}
          min={1}
          max={MAX_AI_IMAGE_VARIANTS}
          value={value.n}
          onChange={(next) => patch({ n: Math.max(1, Math.min(MAX_AI_IMAGE_VARIANTS, next || 1)) })}
        />
      </label>
      <Checkbox
        className="data-inline-ai-config-checkbox"
        checked={value.auto_update}
        onChange={(checked) => patch({ auto_update: checked })}
        label={t('aiConfig.autoRegenerateSourceField')}
      />
    </div>
  )
}
