import { useTranslation } from 'react-i18next'
import { Segmented } from '@kition/base/editor'

export type LongTextShowAs = 'text' | 'markdown'

export function FieldShowAsSection({
  value,
  onChange,
}: {
  value: LongTextShowAs
  onChange: (next: LongTextShowAs) => void
}) {
  const { t } = useTranslation('table')
  return (
    <div className="flex flex-col gap-2">
      <span className="text-sm font-medium">{t('fieldConfig.showAs')}</span>
      <Segmented<LongTextShowAs>
        label={t('fieldConfig.showAs')}
        value={value}
        fill
        segments={[
          { value: 'text', label: t('fieldConfig.showAsText') },
          { value: 'markdown', label: t('fieldConfig.showAsMarkdown') },
        ]}
        onChange={onChange}
        testId="field-show-as"
      />
    </div>
  )
}
