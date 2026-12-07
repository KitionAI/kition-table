import { describe, expect, it } from 'vitest'
import { IMPORT_ACCEPT, fileDragHint, fileDropOutcome, importFileKind, importTitle } from './importFiles'

const file = (name: string) => new File(['x'], name)
const status = { field: { title: 'Status' }, attaches: false }
const files = { field: { title: 'Files' }, attaches: true }

describe('import files', () => {
  it('imports CSV, TSV, Excel and OpenDocument spreadsheets, and tells an office lock file from its workbook', () => {
    for (const name of ['a.csv', 'a.TSV', 'a.xlsx', 'a.xlsm', 'a.xls', 'a.ods']) expect(importFileKind(name), name).toBe('spreadsheet')
    for (const name of ['~$budget.xlsx', '.~das_insight_statistics_1780247654990.xlsx', '.~lock.budget.ods#']) expect(importFileKind(name), name).toBe('lockFile')
    for (const name of ['photo.png', 'notes.txt', 'xlsx', 'budget.numbers']) expect(importFileKind(name), name).toBe('other')
    expect(IMPORT_ACCEPT.split(',').filter((entry) => entry.startsWith('.'))).toEqual(['.csv', '.tsv', '.xlsx', '.xlsm', '.xls', '.ods'])
    expect(importTitle('Q3 budget.XLS')).toBe('Q3 budget')
    expect(importTitle('report.pdf')).toBe('report.pdf')
  })

  it('says what a drag of files will do where it is', () => {
    expect(fileDragHint(files, 'Tasks', true)).toEqual({ key: 'fileDrop.attachHint', values: { field: 'Files' } })
    expect(fileDragHint(status, 'Tasks', true)).toEqual({ key: 'fileDrop.importHint', values: { table: 'Tasks' } })
    expect(fileDragHint(null, 'Tasks', false)).toEqual({ key: 'fileDrop.attachOnlyHint', values: {} })
  })

  it('attaches on an attachment cell, imports one spreadsheet anywhere else, and refuses the rest with the reason', () => {
    expect(fileDropOutcome([file('a.png')], files, true)).toEqual({ kind: 'attach' })
    const sheet = file('budget.xlsx')
    expect(fileDropOutcome([sheet], status, true)).toEqual({ kind: 'import', file: sheet })
    expect(fileDropOutcome([sheet], null, true)).toEqual({ kind: 'import', file: sheet })
    expect(fileDropOutcome([file('.~das_insight.xlsx')], status, true)).toEqual({ kind: 'refuse', key: 'fileDrop.lockFile', values: { name: '.~das_insight.xlsx' } })
    expect(fileDropOutcome([sheet, file('b.csv')], null, true)).toEqual({ kind: 'refuse', key: 'fileDrop.oneAtATime', values: {} })
    expect(fileDropOutcome([file('a.png')], status, true)).toEqual({ kind: 'refuse', key: 'fileDrop.notAttachmentField', values: { name: 'a.png', field: 'Status' } })
    expect(fileDropOutcome([file('a.png'), file('b.png')], status, true)).toEqual({ kind: 'refuse', key: 'fileDrop.notAttachmentFieldMany', values: { name: '2', field: 'Status' } })
    expect(fileDropOutcome([file('a.png')], null, true)).toEqual({ kind: 'refuse', key: 'fileDrop.unsupported', values: { name: 'a.png' } })
    // Without an import in the app, a spreadsheet is a file like any other.
    expect(fileDropOutcome([sheet], null, false)).toEqual({ kind: 'refuse', key: 'fileDrop.attachOnly', values: { name: 'budget.xlsx' } })
  })
})
