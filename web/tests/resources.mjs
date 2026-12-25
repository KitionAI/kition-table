// The files the kit brings, as `pnpm fonts` lays them out in public/: by their content, under the names
// the lock beside kit.json gives them.
import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const web = path.dirname(path.dirname(fileURLToPath(import.meta.url)))
export const LOCK = JSON.parse(fs.readFileSync(path.join(web, '..', 'resources.lock.json'), 'utf8'))

/** The file's name in the folder. */
export const nameOf = (file) => `${file.path.split('/')[0]}/${file.sha256}${path.extname(file.path)}`
/** The paths of the grid's faces, and the file of one. */
export const FACES = LOCK.files.map((file) => file.path).filter((name) => name.endsWith('.ttf'))
export const fileAt = (name) => path.join(web, 'public', 'resources', nameOf(LOCK.files.find((file) => file.path === name)))

/** What public/ lacks of the lock, or has another file for, as messages (empty when all is there). */
export function verify() {
  return LOCK.files.flatMap((file) => {
    const at = fileAt(file.path)
    if (!fs.existsSync(at)) return [`${file.path}: missing`]
    return crypto.createHash('sha256').update(fs.readFileSync(at)).digest('hex') === file.sha256 ? [] : [`${file.path}: not the locked file`]
  })
}
