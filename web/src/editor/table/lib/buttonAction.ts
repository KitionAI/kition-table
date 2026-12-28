import { isOpenableUrl } from '@kition/base/editor'
import type { DataField } from '../../types/dataDocument'

/** What a button field does: open a URL, or run one of the app's workflows on the record. */
export type ButtonAction = { kind: 'openUrl'; url?: string } | { kind: 'runWorkflow'; workflowId?: number }

/** A button field's label and action, from its options. */
export function buttonConfig(field: DataField, fallbackLabel: string): { label: string; action: ButtonAction } {
  const options = (field.options ?? {}) as Record<string, unknown>
  const label = typeof options.label === 'string' && options.label ? options.label : field.title || fallbackLabel
  const action = (options.action ?? {}) as Record<string, unknown>
  const kind = action.kind === 'runWorkflow' ? 'runWorkflow' : 'openUrl'
  if (kind === 'openUrl') {
    return { label, action: { kind: 'openUrl', url: typeof action.url === 'string' ? action.url : undefined } }
  }
  return { label, action: { kind: 'runWorkflow', workflowId: typeof action.workflowId === 'number' ? action.workflowId : undefined } }
}

/**
 * The address a button opens, or null: one a host opens (`isOpenableUrl`: http, https, mailto). The
 * address comes with the file, so a script, a file or another app's address in it opens nothing.
 */
export function buttonUrl(action: ButtonAction): string | null {
  return action.kind === 'openUrl' && isOpenableUrl(action.url) ? action.url : null
}
