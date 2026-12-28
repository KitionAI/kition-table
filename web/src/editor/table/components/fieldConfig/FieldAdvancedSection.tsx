import { useTranslation } from 'react-i18next'
import { fieldColorTones } from '../../lib/tableEditorShared'
import { ColorGrid, Select } from '@kition/base/editor'

const TONE_BG: Record<string, string> = {
  gray: 'var(--secondary)',
  yellow: 'rgb(253, 230, 138)',
  blue: 'var(--tint-sky)',
  purple: 'var(--tint-lavender)',
  green: 'rgb(167, 243, 208)',
  red: 'rgb(254, 205, 211)',
}

export function FieldAdvancedSection({
  open,
  columnTone,
  fieldId,
  onColumnToneChange,
}: {
  open: boolean
  columnTone: string
  fieldId: number
  onColumnToneChange: (next: string) => void
}) {
  const { t } = useTranslation('table')
  if (!open) return null
  return (
    <div className="flex flex-col gap-3 rounded-md border border-border bg-muted/30 p-3">
      <span className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
        {t('fieldConfig.advancedProperties')}
      </span>
      <div className="flex flex-col gap-2 text-sm">
        <span className="text-sm font-medium">{t('fieldConfig.columnColor')}</span>
        <Select size="lg" value={columnTone} prefix={<span className="data-inline-tone-dot" style={{ background: TONE_BG[columnTone] ?? 'transparent' }} />} onChange={(event) => onColumnToneChange(event.target.value)}>
          {fieldColorTones.map((tone) => (
            <option key={tone.value} value={tone.value}>{t(tone.labelKey)}</option>
          ))}
        </Select>
        <ColorGrid<string>
          colors={fieldColorTones.map((tone) => ({ color: TONE_BG[tone.value] ?? 'transparent', value: tone.value, label: t(tone.labelKey) }))}
          selected={(swatch) => swatch.value === columnTone}
          onPick={(tone) => onColumnToneChange(tone)}
        />
      </div>
      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <span>{t('fieldConfig.fieldId')}</span>
        <code className="font-mono">{fieldId}</code>
      </div>
    </div>
  )
}
