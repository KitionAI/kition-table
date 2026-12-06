#!/usr/bin/env node
// Writes public/sample/Sample.ktable for the development host (dev.html): a small task list made
// by the built engine (public/engine), so it is exactly a file the kit writes: the Kition document
// file, a ZIP whose first entry is the stored `mimetype` naming the table's media type.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const web = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const engine = path.join(web, 'public', 'engine')
const sdk = await import(pathToFileURL(path.join(engine, 'kition_table_kit.js')).href)
await sdk.default({ module_or_path: fs.readFileSync(path.join(engine, 'kition_table_kit_bg.wasm')) })

const doc = sdk.TableDocument.create('Sample.ktable', 0, 0)
const call = (method, params = {}) => JSON.parse(doc.call(method, JSON.stringify(params))).result
const table = call('file.get').tables[0]
const fields = Object.fromEntries(table.fields.map((field) => [field.title, field.name]))
for (const [title, status, notes] of [
  ['Write the brief', 'Done', 'Shared with the team'],
  ['Collect feedback', 'In progress', ''],
  ['Plan the launch', 'To do', 'After feedback'],
]) {
  call('record.add', { tableId: table.id, values: { [fields.Title]: title, [fields.Status]: status, [fields.Notes]: notes } })
}
const bytes = doc.save()
const MEDIA_TYPE = 'application/vnd.kition.table+zip'
const head = Buffer.from(bytes.subarray(0, 38 + MEDIA_TYPE.length)).toString('latin1')
if (!head.startsWith('PK\u0003\u0004') || head.slice(30) !== `mimetype${MEDIA_TYPE}`) {
  throw new Error('the engine did not write a .ktable (the Kition document file)')
}
fs.mkdirSync(path.join(web, 'public', 'sample'), { recursive: true })
fs.writeFileSync(path.join(web, 'public', 'sample', 'Sample.ktable'), bytes)
doc.free()
console.log('wrote public/sample/Sample.ktable')
