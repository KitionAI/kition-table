import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { DataField, DataFieldOptions } from '../../../../types/dataDocument'
import { readChoices } from './choices'
import { ValueMultiSelect } from './ValueMultiSelect'
import { ValueSingleSelect } from './ValueSingleSelect'

/**
 * Regression (cases/regressions/issue-filter-option-choices): the engine stores a select field's
 * options as strings, and the filter read only `{ name }` objects, so a single- or multiple-choice
 * filter value listed "No options" for every real field.
 */
function field(type: DataField['kind'], options: DataFieldOptions | null): DataField {
  return {
    id: 7, userId: 1, documentId: 1, tableId: 1,
    name: 'status', title: 'Status', kind: type,
    required: false, unique: false, readonly: false, isPrimary: false,
    order: 0,
    options, aiConfig: null,
    createdAt: '', updatedAt: '',
  }
}

let container: HTMLDivElement | null = null
let root: Root | null = null

function render(element: ReturnType<typeof createElement>) {
  container = document.createElement('div')
  document.body.appendChild(container)
  act(() => {
    root = createRoot(container!)
    root.render(element)
  })
  return container
}

afterEach(() => {
  act(() => root?.unmount())
  root = null
  container?.remove()
  container = null
})

describe('readChoices', () => {
  it('reads the choices the engine stores, as strings, with their tones', () => {
    const choices = readChoices(field('singleSelect', { choices: ['To do', 'Done'], choiceTones: { Done: { preset: 'green' } } }))
    expect(choices.map((choice) => choice.name)).toEqual(['To do', 'Done'])
    expect(choices.map((choice) => choice.id)).toEqual(['To do', 'Done'])
    expect(choices[1].color).toBe('var(--tint-mint)')
    expect(choices[0].color).toMatch(/^var\(--tint-/)
  })

  it('reads numbers and { name } objects as their text, each once, and skips empty ones', () => {
    const choices = readChoices(field('multiSelect', { choices: [3, { name: 'Done' }, ' Done ', '', null] as never }))
    expect(choices.map((choice) => choice.name)).toEqual(['3', 'Done'])
  })

  it('reads nothing from a field without choices', () => {
    expect(readChoices(field('singleSelect', null))).toEqual([])
    expect(readChoices(field('singleSelect', { choices: 'To do' } as never))).toEqual([])
  })
})

describe('the filter values of select fields', () => {
  it('lists the options of a single-choice field and picks one', () => {
    const onChange = vi.fn()
    render(createElement(ValueSingleSelect, { field: field('singleSelect', { choices: ['To do', 'Done'] }), value: null, onChange }))
    act(() => container!.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!.click())
    const rows = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]'))
    expect(rows.map((row) => row.textContent)).toEqual(['To do', 'Done'])
    expect(document.body.textContent).not.toContain('No options')
    act(() => rows[1].click())
    expect(onChange).toHaveBeenCalledWith('Done')
  })

  it('lists the options of a multiple-choice field and checks them', () => {
    const onChange = vi.fn()
    render(createElement(ValueMultiSelect, { field: field('multiSelect', { choices: ['Red', 'Blue'] }), value: ['Blue'], onChange }))
    act(() => container!.querySelector<HTMLButtonElement>('button[aria-expanded]')!.click())
    // The options are a menu of check rows (Tessera's MenuItem, keepOpen).
    const rows = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]'))
    expect(rows.map((row) => row.querySelector('.kui-menu-item-label')?.textContent)).toEqual(['Red', 'Blue'])
    expect(rows.map((row) => row.getAttribute('aria-checked'))).toEqual(['false', 'true'])
    expect(document.body.textContent).not.toContain('No options')
    act(() => rows[0].click())
    expect(onChange).toHaveBeenCalledWith(['Blue', 'Red'])
  })
})
