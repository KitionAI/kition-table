import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { TableEditorToolbarHeader } from './TableEditorToolbarHeader'

let container: HTMLDivElement
let root: Root | null = null

beforeEach(() => {
  container = document.createElement('div')
  document.body.appendChild(container)
})

afterEach(() => {
  act(() => root?.unmount())
  root = null
  container.remove()
  vi.unstubAllGlobals()
})

describe('TableEditorToolbarHeader', () => {
  it('names the drop-down by the open view and renames it from the view menu', () => {
    const onRenameView = vi.fn()

    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        tableViews: [{ id: 31, title: 'Grid view', kind: 'grid' }],
        activeViewId: 31,
        onSelectView: vi.fn(),
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView,
        onDuplicateView: vi.fn(),
        onDeleteView: vi.fn(),
        busy: false,
      } as never))
    })

    // The view's drop-down is named by the open view's title; its menu lists the view,
    // checked as the open one, then the view's actions.
    const switcher = container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')
    expect(switcher?.textContent).toBe('Grid view')
    act(() => {
      switcher?.click()
    })
    expect(container.querySelector<HTMLInputElement>('[data-testid="data-view-rename-31"]')).toBeNull()
    const option = document.body.querySelector<HTMLButtonElement>('[data-testid="data-view-option-31"]')
    expect(option?.textContent).toBe('Grid view')
    expect(option?.getAttribute('aria-checked')).toBe('true')
    expect(Array.from(document.body.querySelectorAll('[role="menuitem"]')).map((item) => item.textContent)).toEqual([
      'Rename view',
      'Duplicate view',
      'Delete view',
    ])
    act(() => {
      document.body.querySelector<HTMLButtonElement>('[role="menuitem"]')?.click()
    })
    const renameInput = container.querySelector<HTMLInputElement>('[data-testid="data-view-rename-31"]')
    act(() => {
      const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
      setValue?.call(renameInput, 'Inbox grid')
      renameInput?.dispatchEvent(new Event('input', { bubbles: true }))
      renameInput?.blur()
    })

    expect(onRenameView).toHaveBeenCalledWith(31, 'Inbox grid')
  })

  it('shows a grid view by its own title, whatever it is', () => {
    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        tableViews: [{ id: 31, title: 'All messages', kind: 'grid' }],
        activeViewId: 31,
        onSelectView: vi.fn(),
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView: vi.fn(),
        onDuplicateView: vi.fn(),
        onDeleteView: vi.fn(),
        busy: false,
      } as never))
    })

    expect(container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.textContent).toBe('All messages')
  })

  it('duplicates and deletes a view from the view drop-down', () => {
    const onDuplicateView = vi.fn()
    const onDeleteView = vi.fn()

    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        tableViews: [
          { id: 31, title: 'Grid view', kind: 'grid' },
          { id: 32, title: 'Gallery view', kind: 'gallery' },
        ],
        activeViewId: 31,
        onSelectView: vi.fn(),
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView: vi.fn(),
        onDuplicateView,
        onDeleteView,
        busy: false,
      } as never))
    })

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.click()
    })
    act(() => {
      Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
        .find((item) => item.textContent === 'Duplicate view')
        ?.click()
    })
    expect(onDuplicateView).toHaveBeenCalledWith(31)

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.click()
    })
    act(() => {
      Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
        .find((item) => item.textContent === 'Delete view')
        ?.click()
    })
    expect(onDeleteView).toHaveBeenCalledWith(31)
  })

  it('keeps delete disabled when the table has only one view', () => {
    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        tableViews: [{ id: 31, title: 'Grid view', kind: 'grid' }],
        activeViewId: 31,
        onSelectView: vi.fn(),
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView: vi.fn(),
        onDuplicateView: vi.fn(),
        onDeleteView: vi.fn(),
        busy: false,
      } as never))
    })

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.click()
    })
    const deleteItem = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
      .find((item) => item.textContent === 'Delete view')
    expect(deleteItem?.disabled).toBe(true)
  })

  it('shows another view chosen from the drop-down', () => {
    const onSelectView = vi.fn()
    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        tableViews: [
          { id: 31, title: 'Grid view', kind: 'grid' },
          { id: 32, title: 'Gallery view', kind: 'gallery' },
        ],
        activeViewId: 31,
        onSelectView,
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView: vi.fn(),
        onDuplicateView: vi.fn(),
        onDeleteView: vi.fn(),
        busy: false,
      } as never))
    })

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.click()
    })
    const other = document.body.querySelector<HTMLButtonElement>('[data-testid="data-view-option-32"]')
    expect(other?.getAttribute('aria-checked')).toBe('false')
    act(() => {
      other?.click()
    })
    expect(onSelectView).toHaveBeenCalledWith(32)
  })

  it('offers only the views in a read-only table', () => {
    act(() => {
      root = createRoot(container)
      root.render(createElement(TableEditorToolbarHeader, {
        readOnly: true,
        tableViews: [
          { id: 31, title: 'Grid view', kind: 'grid' },
          { id: 32, title: 'Gallery view', kind: 'gallery' },
        ],
        activeViewId: 31,
        onSelectView: vi.fn(),
        viewCreateOpen: false,
        onToggleViewCreate: vi.fn(),
        onCloseViewCreate: vi.fn(),
        onCreateView: vi.fn(),
        onRenameView: vi.fn(),
        onDuplicateView: vi.fn(),
        onDeleteView: vi.fn(),
        busy: false,
      } as never))
    })

    expect(container.querySelector('.data-inline-add-view')).toBeNull()
    act(() => {
      container.querySelector<HTMLButtonElement>('[data-testid="ktable-view-switcher"]')?.click()
    })
    expect(Array.from(document.body.querySelectorAll('[role="menuitemcheckbox"]')).map((item) => item.textContent)).toEqual(['Grid view', 'Gallery view'])
    expect(document.body.querySelectorAll('[role="menuitem"]').length).toBe(0)
  })
})
