import { useTranslation } from 'react-i18next'
import { GripVerticalIcon as GripVertical, XIcon as X } from '@kition/tessera/icons/react'
import {
  getSelectTone,
  normalizeChoiceTone,
  selectPalette,
  selectToneColors,
} from '../../lib/tableEditorShared'
import { Button, IconButton, MenuButton, MenuItem, TextInput } from '@kition/base/editor'
import { SwatchButton } from '@kition/tessera/ui'

type SelectTone = (typeof selectPalette)[number]

export function FieldChoicesSection({
  choices,
  choiceTones,
  onChoicesChange,
  onChoiceTonesChange,
}: {
  choices: string[]
  choiceTones: Record<string, string>
  onChoicesChange: (next: string[]) => void
  onChoiceTonesChange: (next: Record<string, string>) => void
}) {
  const { t } = useTranslation('table')
  function updateChoice(index: number, nextChoice: string) {
    const previousChoice = choices[index]
    const nextChoices = choices.map((choice, i) => (i === index ? nextChoice : choice))
    onChoicesChange(nextChoices)
    if (previousChoice && previousChoice !== nextChoice) {
      const next = { ...choiceTones }
      if (next[previousChoice] && !next[nextChoice]) next[nextChoice] = next[previousChoice]
      delete next[previousChoice]
      onChoiceTonesChange(next)
    }
  }

  function updateChoiceTone(choice: string, tone: string) {
    onChoiceTonesChange({ ...choiceTones, [choice]: tone })
  }

  return (
    <div className="data-inline-choice-editor">
      <div className="data-inline-choice-editor-head">
        <span>{t('fieldChoices.options')}</span>
        <Button
          variant="link"
          size="2xs"
          onClick={() => onChoicesChange([...choices, t('fieldChoices.optionDefault', { index: choices.length + 1 })])}
        >
          {t('fieldChoices.addOption')}
        </Button>
      </div>
      <div className="data-inline-choice-list">
        {choices.map((choice, index) => {
          const tone =
            normalizeChoiceTone(choiceTones[choice] || '') ||
            getSelectTone(choice || `-${index}`)
          return (
            // The key is the option's place, never its name: a key that changes with each letter
            // makes the row anew, and the box being typed in loses the focus.
            <div key={index} className="data-inline-choice-row">
              <GripVertical className="size-4 text-muted-foreground" />
              <MenuButton
                label={t('fieldChoices.optionColor')}
                trigger={({ open, toggle }) => (
                  <SwatchButton
                    color={selectToneColors[tone as SelectTone] ?? null}
                    aria-label={t('fieldChoices.optionColor')}
                    title={t('fieldChoices.optionColor')}
                    aria-haspopup="menu"
                    aria-expanded={open}
                    onClick={toggle}
                  />
                )}
              >
                {selectPalette.map((item) => (
                  <MenuItem
                    key={item}
                    label={t(`fieldChoices.colors.${item}`)}
                    swatch={selectToneColors[item]}
                    checked={item === tone}
                    onSelect={() => updateChoiceTone(choice, item)}
                  />
                ))}
              </MenuButton>
              <TextInput
                value={choice}
                onChange={(event) => updateChoice(index, event.target.value)}
                placeholder={t('fieldChoices.optionName')}
              />
              <IconButton
                icon={X}
                label={t('fieldChoices.removeOption')}
                size="xs"
                onClick={() => onChoicesChange(choices.filter((_, i) => i !== index))}
              />
            </div>
          )
        })}
      </div>
    </div>
  )
}
