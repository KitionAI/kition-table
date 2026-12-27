// Export: the engine's bytes for each table, named after the document (and the table, in a document
// of several), for the editor frame to write beside the document through the host.
import { describe, expect, it } from 'vitest'
import { decodeBase64, exportPath, exportsSeveralFiles, exportTables, parseAnswer } from './exportFile'

const CSV = btoa('Name,Score\r\nAda,10\r\n')

const engine = (calls: Array<[string, Record<string, unknown>]>) => async (command: string, params: Record<string, unknown>) => {
  calls.push([command, params])
  return JSON.stringify({ format: params.format, extension: params.format, mime: 'x', name: 'People', tableId: params.tableId, bytes: 20, data: CSV })
}

describe('exportFile', () => {
  it('names the new file after the document, in its folder', () => {
    expect(exportPath('Team/People.ktable', 'People.ktable', 'csv')).toBe('Team/People.csv')
    expect(exportPath('People.ktable', 'People.ktable', 'md', 'Q3/Q4')).toBe('People - Q3_Q4.md')
    expect(exportPath('a/Plan.ktable', '', 'csv')).toBe('a/Plan.csv')
    expect(exportPath('', '', 'csv')).toBe('Table.csv')
  })

  it('decodes the base64 the engine answers', () => {
    expect(new TextDecoder().decode(decodeBase64(CSV))).toBe('Name,Score\r\nAda,10\r\n')
  })

  it('refuses an answer without the file asked for', () => {
    expect(() => parseAnswer('null', 'csv')).toThrow(/no CSV file/)
    expect(() => parseAnswer(null, 'md')).toThrow(/no Markdown file/)
    expect(() => parseAnswer(JSON.stringify({ extension: 'md', data: CSV }), 'csv')).toThrow(/no CSV file/)
    expect(parseAnswer(JSON.stringify({ extension: 'csv', data: CSV }), 'csv').data).toBe(CSV)
  })

  it('runs file.export once per table and names each file after the document and the table', async () => {
    const calls: Array<[string, Record<string, unknown>]> = []
    const document = { path: 'Team/People.ktable', name: 'People.ktable' }
    const [one] = await exportTables(engine(calls), document, 'csv', [{ id: 3, title: 'Staff' }], 2)
    expect(calls[0]).toEqual(['file.export', { format: 'csv', tableId: 3 }])
    expect(one.name).toBe('People - Staff.csv')
    expect(new TextDecoder().decode(one.bytes)).toBe('Name,Score\r\nAda,10\r\n')
    const [alone] = await exportTables(engine(calls), document, 'md', [{ id: 1, title: 'Staff' }], 1)
    expect(calls[1]).toEqual(['file.export', { format: 'md', tableId: 1 }])
    expect(alone.name).toBe('People.md')
    const all = await exportTables(engine(calls), document, 'csv', [{ id: 1, title: 'Staff' }, { id: 2, title: 'Places' }], 2)
    expect(all.map((file) => file.name)).toEqual(['People - Staff.csv', 'People - Places.csv'])
    expect(calls.slice(2)).toEqual([['file.export', { format: 'csv', tableId: 1 }], ['file.export', { format: 'csv', tableId: 2 }]])
  })

  it("writes the engine's bytes as they are: the engine marks a CSV file as UTF-8", async () => {
    const document = { path: 'People.ktable', name: 'People.ktable' }
    const marked = String.fromCharCode(0xef, 0xbb, 0xbf) + 'Name\r\n'
    const answer = { format: 'csv', extension: 'csv', mime: 'x', name: 'People', tableId: 1, bytes: 9, data: btoa(marked) }
    const [csv] = await exportTables(async () => JSON.stringify(answer), document, 'csv', [{ id: 1, title: 'Staff' }], 1)
    expect([...csv.bytes.subarray(0, 4)]).toEqual([0xef, 0xbb, 0xbf, 'N'.charCodeAt(0)])
    const [md] = await exportTables(engine([]), document, 'md', [{ id: 1, title: 'Staff' }], 1)
    expect(md.bytes[0]).toBe('N'.charCodeAt(0))
  })

  it('asks for a folder only when All tables writes more than one file', () => {
    expect(exportsSeveralFiles('all', 2)).toBe(true)
    expect(exportsSeveralFiles('all', 1)).toBe(false)
    expect(exportsSeveralFiles('table', 3)).toBe(false)
    expect(exportsSeveralFiles(undefined, 3)).toBe(false)
  })

  it('stops before reading another table when the frame cancels the export', async () => {
    const controller = new AbortController()
    const calls: Array<[string, Record<string, unknown>]> = []
    const run = async (command: string, params: Record<string, unknown>) => {
      const answer = await engine(calls)(command, params)
      controller.abort()
      return answer
    }
    const tables = [{ id: 1, title: 'Staff' }, { id: 2, title: 'Places' }]
    await expect(exportTables(run, { path: 'P.ktable', name: 'P.ktable' }, 'csv', tables, 2, controller.signal))
      .rejects.toMatchObject({ name: 'AbortError' })
    expect(calls).toEqual([['file.export', { format: 'csv', tableId: 1 }]])
  })

  it("the engine's error reaches the caller, and no file is answered", async () => {
    const failing = async (): Promise<string> => {
      throw new Error('Table not found')
    }
    await expect(exportTables(failing, { path: 'P.ktable', name: 'P.ktable' }, 'md', [{ id: 9, title: 'T' }], 1)).rejects.toThrow(/Table not found/)
  })
})
