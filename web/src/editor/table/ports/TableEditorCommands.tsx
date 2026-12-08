import { createContext, useContext, useEffect, useMemo, useSyncExternalStore, type ReactNode } from 'react'
import type { DataInlineViewMode, GridRowHeightKey, ToolbarPanel } from '../lib/tableEditorShared'

/** What the frame's menus ask of the table editor shown (Insert ▸ New record, View ▸ Filter…, …). */
export type TableEditorCommand =
  | { kind: 'addRecord' }
  | { kind: 'addField' }
  | { kind: 'createView'; type: DataInlineViewMode }
  | { kind: 'selectView'; viewId: number }
  | { kind: 'panel'; panel: Exclude<ToolbarPanel, null> }
  | { kind: 'rowHeight'; value: GridRowHeightKey }
  | { kind: 'duplicateSelected' }
  | { kind: 'deleteSelected' }
  | { kind: 'search' }

/**
 * The table editor's state the menus draw (which rows show, which are checked) and its `run`; null
 * while no table is shown (a dashboard, the file opening).
 */
export type TableEditorCommands = {
  readOnly: boolean
  viewMode: DataInlineViewMode
  views: ReadonlyArray<{ id: number; title: string; kind: DataInlineViewMode }>
  activeViewId: number | null
  rowHeight: GridRowHeightKey
  selectedCount: number
  run: (command: TableEditorCommand) => void
}

/** The one place the editor publishes its commands and the frame's menus read them. */
export function createTableEditorCommandsStore() {
  let current: TableEditorCommands | null = null
  const listeners = new Set<() => void>()
  return {
    get: () => current,
    set(next: TableEditorCommands | null) {
      if (next === current) return
      current = next
      for (const listener of listeners) listener()
    },
    subscribe(listener: () => void) {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    },
  }
}

export type TableEditorCommandsStore = ReturnType<typeof createTableEditorCommandsStore>

const StoreContext = createContext<TableEditorCommandsStore | null>(null)

export function TableEditorCommandsProvider({ store, children }: { store: TableEditorCommandsStore; children: ReactNode }) {
  return <StoreContext.Provider value={store}>{children}</StoreContext.Provider>
}

/** Publishes the editor's commands while it is mounted (nothing outside a provider). */
export function usePublishTableEditorCommands(commands: TableEditorCommands | null) {
  const store = useContext(StoreContext)
  useEffect(() => {
    store?.set(commands)
  }, [store, commands])
  useEffect(() => () => store?.set(null), [store])
}

/** The shown editor's commands, for the menus; null when none is shown. */
export function useTableEditorCommands(store: TableEditorCommandsStore): TableEditorCommands | null {
  return useSyncExternalStore(store.subscribe, store.get, store.get)
}

/** A store for an app that draws the menus beside the editor. */
export function useTableEditorCommandsStore() {
  return useMemo(createTableEditorCommandsStore, [])
}
