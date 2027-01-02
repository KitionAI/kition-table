// src/features/table/components/TableFieldConfigPanel.spec.tsx
import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { FieldConfigPanel } from './TableFieldConfigPanel'
import type { DataField } from '../../types/dataDocument'

;(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true

let container: HTMLDivElement
let root: Root | null = null

const baseField: DataField = {
  id: 1,
  userId: 1,
  documentId: 1,
  tableId: 1,
  name: 'title',
  title: 'Title',
  description: '',
  kind: 'text',
  required: false,
  readonly: false,
  isPrimary: true,
  formula: '',
  aiConfig: null,
  options: { columnTone: { preset: 'slate' } },
  order: 0,
} as unknown as DataField

const secondField: DataField = { ...baseField, id: 2, name: 'desc', title: 'Desc', kind: 'longText', isPrimary: false }
const dateField: DataField = {
  ...baseField,
  id: 3,
  name: 'received_at',
  title: 'Received At',
  kind: 'datetime',
  isPrimary: false,
  options: { dateFormat: 'yearMonthDayTimeSlash' },
}
const selectField: DataField = {
  ...baseField,
  id: 4,
  name: 'status',
  title: 'Status',
  kind: 'singleSelect',
  isPrimary: false,
  options: { choices: ['Plan', 'In progress', 'Done'], choiceTones: { Plan: { preset: 'red' }, Done: { preset: 'green' } } },
}

async function mount(node: ReturnType<typeof createElement>) {
  container = document.createElement('div')
  document.body.appendChild(container)
  await act(async () => {
    root = createRoot(container)
    root.render(node)
    await Promise.resolve()
  })
  // RightSheet slides in on the next animation frame; let that update land inside act rather
  // than as stray scheduler work later.
  await act(async () => {
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()))
  })
}

async function unmount() {
  await act(async () => { root?.unmount() })
  root = null
  container?.remove()
}

describe('FieldConfigPanel', () => {
  // Unmount after every test, the last one included: a sheet left mounted keeps its animation
  // frame and listeners alive, and React work it schedules can run after jsdom is torn down
  // ("window is not defined").
  afterEach(async () => { await unmount() })

  it('Save is disabled while no edits have been made', async () => {
    await mount(
      createElement(FieldConfigPanel, {
        field: baseField,
        fields: [baseField, secondField],
        busy: false,
        onClose: () => {},
        onSave: () => {},
      }),
    )
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const save = buttons.find((b) => b.textContent?.trim() === 'Save')
    expect(save?.disabled).toBe(true)
  })

  it('does not expose the legacy required-field switch', async () => {
    await mount(
      createElement(FieldConfigPanel, {
        field: { ...baseField, required: true },
        fields: [{ ...baseField, required: true }, secondField],
        busy: false,
        onClose: () => {},
        onSave: () => {},
      }),
    )

    expect(container.querySelector('[data-testid="field-required-switch"]')).toBeNull()
  })

  it('typing in name enables Save and calls onSave with new title', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    const onClose = vi.fn()
    await mount(
      createElement(FieldConfigPanel, {
        field: baseField,
        fields: [baseField, secondField],
        busy: false,
        onClose,
        onSave,
      }),
    )
    const nameInput = container.querySelector('input') as HTMLInputElement
    await act(async () => {
      const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
      nativeSetter?.call(nameInput, 'Renamed')
      nameInput.dispatchEvent(new Event('input', { bubbles: true }))
    })
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const save = buttons.find((b) => b.textContent?.trim() === 'Save')!
    expect(save.disabled).toBe(false)
    await act(async () => { save.click() })
    expect(onSave).toHaveBeenCalledTimes(1)
    expect(onSave.mock.calls[0][0]).toMatchObject({ title: 'Renamed' })
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('Cancel with no edits closes immediately (no dialog)', async () => {
    const onClose = vi.fn()
    await mount(
      createElement(FieldConfigPanel, {
        field: baseField,
        fields: [baseField, secondField],
        busy: false,
        onClose,
        onSave: () => {},
      }),
    )
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const cancel = buttons.find((b) => b.textContent?.trim() === 'Cancel')!
    await act(async () => { cancel.click() })
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('Cancel after edit opens the dirty confirm dialog; Discard closes without save', async () => {
    const onSave = vi.fn()
    const onClose = vi.fn()
    await mount(
      createElement(FieldConfigPanel, {
        field: baseField,
        fields: [baseField, secondField],
        busy: false,
        onClose,
        onSave,
      }),
    )
    const nameInput = container.querySelector('input') as HTMLInputElement
    await act(async () => {
      const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
      nativeSetter?.call(nameInput, 'Changed')
      nameInput.dispatchEvent(new Event('input', { bubbles: true }))
    })
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    await act(async () => { buttons.find((b) => b.textContent?.trim() === 'Cancel')!.click() })
    const discard = Array.from(document.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Discard',
    ) as HTMLButtonElement | undefined
    expect(discard).toBeDefined()
    await act(async () => { discard!.click() })
    expect(onSave).not.toHaveBeenCalled()
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('longText shows Show as section; selecting Markdown saves options.showAs = "markdown"', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    await mount(
      createElement(FieldConfigPanel, {
        field: secondField,
        fields: [baseField, secondField],
        busy: false,
        onClose: () => {},
        onSave,
      }),
    )
    const markdown = container.querySelector('[data-testid="field-show-as-markdown"]') as HTMLButtonElement | null
    expect(markdown).not.toBeNull()
    await act(async () => { markdown!.click() })
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const save = buttons.find((b) => b.textContent?.trim() === 'Save')!
    expect(save.disabled).toBe(false)
    await act(async () => { save.click() })
    expect(onSave).toHaveBeenCalledTimes(1)
    expect(onSave.mock.calls[0][0].options.showAs).toBe('markdown')
  })

  it('non-longText fields do not render Show as section and save with showAs undefined', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    await mount(
      createElement(FieldConfigPanel, {
        field: baseField,
        fields: [baseField, secondField],
        busy: false,
        onClose: () => {},
        onSave,
      }),
    )
    expect(container.querySelector('[data-testid="field-show-as-markdown"]')).toBeNull()
    const nameInput = container.querySelector('input') as HTMLInputElement
    await act(async () => {
      const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
      nativeSetter?.call(nameInput, 'Renamed')
      nameInput.dispatchEvent(new Event('input', { bubbles: true }))
    })
    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const save = buttons.find((b) => b.textContent?.trim() === 'Save')!
    await act(async () => { save.click() })
    expect(onSave.mock.calls[0][0].options.showAs).toBeUndefined()
  })

  it('date fields save the selected display format in field options', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    await mount(
      createElement(FieldConfigPanel, {
        field: dateField,
        fields: [baseField, dateField],
        busy: false,
        onClose: () => {},
        onSave,
      }),
    )

    const formatSelect = container.querySelector('select[data-testid="field-date-format"]') as HTMLSelectElement
    expect(formatSelect).not.toBeNull()
    await act(async () => {
      const nativeSetter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set
      nativeSetter?.call(formatSelect, 'dayMonthYearSlash')
      formatSelect.dispatchEvent(new Event('change', { bubbles: true }))
    })

    const buttons = Array.from(container.querySelectorAll('button')) as HTMLButtonElement[]
    const save = buttons.find((button) => button.textContent?.trim() === 'Save')!
    expect(save.disabled).toBe(false)
    await act(async () => { save.click() })

    expect(onSave.mock.calls[0][0].options.dateFormat).toBe('dayMonthYearSlash')
  })

  // Regression (cases/regressions/issue-option-name-typing): each letter made the option's row
  // anew, so its box lost the focus and the letters after the first went nowhere.
  it('an option name keeps the focus while it is typed, letter by letter', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined)
    await mount(
      createElement(FieldConfigPanel, {
        field: selectField,
        fields: [baseField, selectField],
        busy: false,
        onClose: () => {},
        onSave,
      }),
    )
    const optionBoxes = () => Array.from(container.querySelectorAll<HTMLInputElement>('input[placeholder="Option name"]'))
    // A letter goes to the box that has the focus, as from a keyboard; with none it goes nowhere.
    const type = async (letter: string) => {
      const target = document.activeElement
      if (!(target instanceof HTMLInputElement)) return
      await act(async () => {
        const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
        nativeSetter?.call(target, target.value + letter)
        target.dispatchEvent(new Event('input', { bubbles: true }))
      })
    }

    const box = optionBoxes()[0]
    await act(async () => { box.focus() })
    for (const letter of 'ned') await type(letter)

    expect(optionBoxes().map((input) => input.value)).toEqual(['Planned', 'In progress', 'Done'])
    expect(optionBoxes()[0]).toBe(box)
    expect(document.activeElement).toBe(box)

    const save = Array.from(container.querySelectorAll('button')).find((button) => button.textContent?.trim() === 'Save')!
    await act(async () => { save.click() })
    expect(onSave.mock.calls[0][0].options.choices).toEqual(['Planned', 'In progress', 'Done'])
    expect(onSave.mock.calls[0][0].options.choiceTones).toMatchObject({ Planned: { preset: 'red' }, Done: { preset: 'green' } })
  })
})
