import { useTranslation } from 'react-i18next'
import { ChevronDownIcon as ChevronDown, XIcon as X } from '@kition/tessera/icons/react'
import { Button, MenuButton, MenuItem } from '@kition/base/editor'
import type { DataField } from '../../../../types/dataDocument'
import { cn } from '../../../../../lib/cn'
import type { FilterValue } from '../../types'
import { readChoices } from './choices'

/**
 * Some of a select field's options: a Tessera menu of check rows that stays open as they are
 * ticked (keepOpen), each with the option's tint before its name. Escape or a press outside closes
 * it, before the filter's panel around it. The chosen ones show as chips on the button.
 */
export function ValueMultiSelect({
  field,
  value,
  onChange,
}: {
  field: DataField
  value: FilterValue
  onChange: (next: FilterValue) => void
}) {
  const { t } = useTranslation('table')
  const choices = readChoices(field)
  const selectedNames = Array.isArray(value) ? value : []

  function toggle(name: string) {
    const set = new Set(selectedNames)
    if (set.has(name)) set.delete(name)
    else set.add(name)
    onChange(Array.from(set))
  }
  function remove(name: string) {
    onChange(selectedNames.filter((n) => n !== name))
  }

  return (
    <div className="data-inline-filter-value">
      <MenuButton
        portal
        label={t('filter.chooseOptions')}
        minWidth={200}
        matchWidth
        emptyText={t('filter.noOptions')}
        trigger={({ open, toggle: toggleMenu }) => (
          <Button
            size="sm"
            className={cn('data-inline-filter-cell-button', selectedNames.length === 0 && 'is-placeholder')}
            aria-haspopup="menu"
            aria-expanded={open}
            onClick={toggleMenu}
          >
            {selectedNames.length === 0 ? (
              <span className="data-inline-filter-cell-label">{t('filter.chooseOptions')}</span>
            ) : (
              <span className="data-inline-filter-chip-list">
                {selectedNames.map((name) => {
                  const c = choices.find((x) => x.name === name)
                  return (
                    <span
                      key={name}
                      className="data-inline-filter-chip"
                      style={c?.color ? { background: c.color } : undefined}
                    >
                      {name}
                      <span
                        role="button"
                        className="data-inline-filter-chip-remove"
                        onClick={(e) => {
                          e.stopPropagation()
                          remove(name)
                        }}
                      >
                        <X className="size-3" />
                      </span>
                    </span>
                  )
                })}
              </span>
            )}
            <ChevronDown className="size-3.5 opacity-70" />
          </Button>
        )}
      >
        {choices.map((c) => (
          <MenuItem
            key={c.id}
            label={c.name}
            checked={selectedNames.includes(c.name)}
            keepOpen
            lead={c.color ? <span className="data-inline-filter-choice-dot" style={{ background: c.color }} /> : undefined}
            data-choice={c.name}
            onSelect={() => toggle(c.name)}
          />
        ))}
      </MenuButton>
    </div>
  )
}
