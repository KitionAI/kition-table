// A button field's address (regressions/issue-button-address): only one a host opens (http, https,
// mailto) opens, wherever the button is drawn. The address comes with the file.
import { describe, expect, it } from 'vitest'
import type { DataField } from '../../types/dataDocument'
import { buttonConfig, buttonUrl } from './buttonAction'

const action = (url?: string) => buttonConfig({ title: 'Go', options: { action: { kind: 'openUrl', url } } } as unknown as DataField, 'Run').action

describe('buttonUrl', () => {
  it('answers a web or mail address, and null for any other', () => {
    expect(buttonUrl(action('https://kition.ai'))).toBe('https://kition.ai')
    expect(buttonUrl(action('mailto:ada@example.com'))).toBe('mailto:ada@example.com')
    for (const url of ['javascript:alert(1)', 'file:///etc/hosts', 'someapp://run', 'kition.ai', '', undefined]) expect(buttonUrl(action(url)), String(url)).toBeNull()
    expect(buttonUrl({ kind: 'runWorkflow', workflowId: 3 })).toBeNull()
  })
})
