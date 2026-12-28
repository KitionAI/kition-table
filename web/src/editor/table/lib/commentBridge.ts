/**
 * Comments on a table (KitCommon CM-C): where the editor frame's comments meet the grid. The frame
 * asks for the selection's anchor when New Comment is pressed and shows a thread's place when one
 * is chosen in the panel; the grid shown answers both. A thread is on records and fields of one
 * table (`bindings/wasm/src/comments.rs`):
 *
 * - a cell, or cells of one field: `{ ids: ["record:…", …], field: "field:…" }`;
 * - a range over several fields: `{ ids: [records…, fields…] }`;
 * - whole records `{ ids: ["record:…", …] }`, whole fields `{ ids: ["field:…", …] }`;
 * - `page` the table (`table:…`), `quote` the words selected in a cell being edited, `label` a short
 *   name of the place in the person's language.
 *
 * The anchor names objects by their ids (the ones `table_inspect` reads); the editor's grid names
 * them by its integers, which `collaborationIds` translates both ways.
 */
import { createContext, useContext } from 'react'
import type { CommentAnchor } from '@kition/base/editor'

export const RECORD = 'record:'
export const FIELD = 'field:'
export const TABLE = 'table:'

/** Where an object of the document is, in the editor's integers (`collaborationIds`' `objects`). */
export type LocalPlace = { record?: number; field?: number; table?: number; view?: number }

/** What `collaborationIds` answers. */
export type CommentIds = {
  table: string | null
  fields: Array<[number, string | null, string, string]>
  records: Array<[number, string | null]>
  objects: Array<[string, LocalPlace]>
}

export type CommentIdsQuery = { tableId?: number; recordIds?: number[]; objects?: string[] }

/** What the grid shown does for the comments. */
export type CommentGrid = {
  tableId: number
  /** The selection's anchor (the active cell when nothing more is selected), or null. */
  anchor: () => Promise<CommentAnchor | null>
  /** Scrolls to the place of `anchor` and selects it; false when it does not show here. */
  reveal: (anchor: CommentAnchor) => Promise<boolean>
  /** Selects the whole field `fieldId` (its column). */
  selectField: (fieldId: number) => void
}

/** The parts of an anchor: its records, its fields (`field` among them) and its table, as object ids. */
export function anchorParts(anchor: CommentAnchor | null | undefined) {
  const ids = anchor?.ids ?? []
  const records = ids.filter((id) => id.startsWith(RECORD)).map((id) => id.slice(RECORD.length))
  const fields = [...ids.filter((id) => id.startsWith(FIELD)), ...(anchor?.field ? [anchor.field] : [])].filter((id) => id.startsWith(FIELD)).map((id) => id.slice(FIELD.length))
  const table = anchor?.page?.startsWith(TABLE) ? anchor.page.slice(TABLE.length) : null
  return { records, fields, table }
}

/**
 * The bridge between the frame's comments and the grid shown: App makes one, the grid registers
 * itself while it shows (`grid`), and App shows another table when a thread's place is there
 * (`showTable`), after which the grid reveals the place it finds `pending`.
 */
export class CommentBridge {
  grid: CommentGrid | null = null
  /** A place to reveal once the grid of its table shows. */
  pending: CommentAnchor | null = null
  showTable: ((tableId: number) => void) | null = null

  constructor(readonly ids: (query: CommentIdsQuery) => Promise<CommentIds>) {}

  /** The selection's anchor in the grid shown; null when no grid shows. */
  async anchor(): Promise<CommentAnchor | null> {
    return this.grid ? this.grid.anchor() : null
  }

  /** Shows the place of `anchor`: its table first when another one shows. */
  async reveal(anchor: CommentAnchor): Promise<void> {
    const { table } = anchorParts(anchor)
    if (!table) return
    const answer = await this.ids({ objects: [table] })
    const tableId = answer.objects.find(([id]) => id === table)?.[1].table
    if (tableId == null) return
    if (this.grid && this.grid.tableId === tableId) {
      await this.grid.reveal(anchor)
      return
    }
    this.pending = anchor
    this.showTable?.(tableId)
  }

  /** The place waiting for the grid of the table `table` (its object id), once. */
  take(table: string): CommentAnchor | null {
    const pending = this.pending
    if (!pending || anchorParts(pending).table !== table) return null
    this.pending = null
    return pending
  }
}

export const CommentBridgeContext = createContext<CommentBridge | null>(null)

export function useCommentBridge(): CommentBridge | null {
  return useContext(CommentBridgeContext)
}
