import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { SparklesIcon as Sparkles } from '@kition/tessera/icons/react'
import { Button, Disclosure } from '@kition/base/editor'

import type { DataField } from '../../../types/dataDocument'
import type { AnyAIConfig } from '../../../types/aiConfig'
import { AIConfigPanel } from '../aiConfig/AIConfigPanel'

export function FieldAIConfigCard({
  field,
  fields,
  value,
  onChange,
}: {
  field: DataField
  fields: DataField[]
  value: AnyAIConfig | undefined
  onChange: (next: AnyAIConfig | undefined) => void
}) {
  const { t } = useTranslation('table')
  const hasConfig = Boolean(value?.enabled)
  const [expanded, setExpanded] = useState(hasConfig)

  useEffect(() => {
    setExpanded(Boolean(value?.enabled))
  }, [value?.enabled])

  return (
    <Disclosure
      className="w-full rounded-md border border-border px-3 text-sm"
      title={
        <span className="inline-flex items-center gap-x-1">
          <Sparkles className="size-4 text-primary" />
          {t('fieldConfig.aiConfig')}
        </span>
      }
      open={expanded}
      onOpenChange={setExpanded}
      triggerProps={{ 'data-testid': 'field-ai-config-toggle' }}
      actions={
        hasConfig ? (
          <Button variant="link" size="2xs" data-testid="field-ai-config-remove" onClick={() => onChange(undefined)}>
            {t('fieldConfig.removeConfig')}
          </Button>
        ) : undefined
      }
    >
      <div className="space-y-4 pb-3">
        <AIConfigPanel chrome="embedded" field={field} fields={fields} value={value} onChange={onChange} />
      </div>
    </Disclosure>
  )
}
