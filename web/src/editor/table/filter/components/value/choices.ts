import type { DataField } from '../../../../types/dataDocument'
import { getSelectChoiceTone, normalizeChoiceList, selectToneColors } from '../../../lib/tableEditorShared'

export type Choice = { id: string; name: string; color?: string }

/**
 * A select field's options for a filter value: the engine stores them as strings
 * (`options.choices: ["To do", "Done"]`, their tones in `options.choiceTones`, each `{ preset }`), and the
 * editor reads them as the grid and the field settings do (`normalizeChoiceList`: trimmed,
 * each once, numbers and `{ name }` objects from older or agent-written data as their text).
 * Each takes the colour the grid draws it in.
 */
export function readChoices(field: DataField): Choice[] {
  return normalizeChoiceList(field).map((name) => ({
    id: name,
    name,
    color: selectToneColors[getSelectChoiceTone(field, name) as keyof typeof selectToneColors],
  }))
}
