import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import type { NumericSummary } from '../hooks/useGridSummary'

export function TableEditorFooter({
  readOnly = false,
  shownCount,
  numericSummaries,
  selectedRecordCount,
  end,
}: {
  readOnly?: boolean
  /** How many records the view shows. */
  shownCount: number
  numericSummaries: NumericSummary[]
  selectedRecordCount: number
  /** After the hint: the host's document state, when it draws no status bar. */
  end?: ReactNode
}) {
  const { t } = useTranslation('table')

  const hint = selectedRecordCount
    ? t('footer.selectedCount', { count: selectedRecordCount })
    : readOnly ? null : t('footer.editHint')
  return (
    <div className="data-inline-footer">
      <span>
        {t('footer.recordsCount', { count: shownCount })}
      </span>
      {numericSummaries.length ? (
        <div className="data-inline-aggregates">
          {numericSummaries.map((item) => (
            <span key={item.field.id}>
              {t('footer.aggregate', {
                title: item.field.title,
                sum: item.sum.toLocaleString(),
                avg: item.average.toLocaleString(undefined, {
                  maximumFractionDigits: 2,
                }),
              })}
            </span>
          ))}
        </div>
      ) : null}
      {end ? (
        <span className="flex items-center gap-3">
          {hint && <span>{hint}</span>}
          {end}
        </span>
      ) : hint && <span>{hint}</span>}
    </div>
  )
}
