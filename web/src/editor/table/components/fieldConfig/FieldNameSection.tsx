import { useTranslation } from 'react-i18next'
import { PlusIcon as Plus } from '@kition/tessera/icons/react'
import { Button, Textarea, TextInput } from '@kition/base/editor'

export function FieldNameSection({
  name,
  description,
  onNameChange,
  onDescriptionChange,
  onToggleAdvanced,
}: {
  name: string
  description: string
  onNameChange: (next: string) => void
  onDescriptionChange: (next: string) => void
  onToggleAdvanced: () => void
}) {
  const { t } = useTranslation('table')
  const showDescription = description.length > 0
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between">
        <span className="text-sm font-medium">{t('fieldConfig.name')}</span>
        <Button variant="link" size="2xs" data-testid="field-advanced-toggle" onClick={onToggleAdvanced}>
          {t('fieldConfig.advancedProperties')}
        </Button>
      </div>
      <TextInput
        size="lg"
        value={name}
        onChange={(event) => onNameChange(event.target.value)}
        placeholder={t('fieldConfig.fieldNamePlaceholder')}
      />
      {showDescription ? (
        <Textarea
          data-testid="field-description"
          value={description}
          onChange={(event) => onDescriptionChange(event.target.value)}
          placeholder={t('fieldConfig.descriptionPlaceholder')}
          className="min-h-12 resize-y"
        />
      ) : (
        <div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="field-description-add"
            onClick={() => onDescriptionChange(' ')}
            className="gap-1"
          >
            <Plus className="size-4" />
            {t('fieldConfig.addDescription')}
          </Button>
        </div>
      )}
    </div>
  )
}
