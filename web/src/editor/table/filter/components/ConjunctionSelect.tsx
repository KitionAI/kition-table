import { useTranslation } from 'react-i18next'
import { MenuSelect } from '@kition/tessera/ui'
import { cn } from '../../../../lib/cn'
import type { FilterConjunction } from '../types'

const PHRASE_KEYS: Record<FilterConjunction, string> = {
  and: 'filter.conjunction.and',
  or: 'filter.conjunction.or',
}

/** Whether a group's conditions all hold (and) or any one does (or): a Tessera MenuSelect. */
export function ConjunctionSelect({
  value,
  onChange,
  className,
}: {
  value: FilterConjunction
  onChange: (next: FilterConjunction) => void
  className?: string
}) {
  const { t } = useTranslation('table')
  return (
    <div className={cn('data-inline-filter-conjunction', className)}>
      <MenuSelect<FilterConjunction>
        size="xs"
        value={value}
        options={(['and', 'or'] as FilterConjunction[]).map((opt) => ({ value: opt, label: t(PHRASE_KEYS[opt]) }))}
        label={t('filter.conjunctionLabel')}
        onChange={onChange}
      />
    </div>
  )
}
