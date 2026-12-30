import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { Photo } from './library'

// One pending value per photo. While a write is in flight the next draft replaces
// older unsent text, never the text of another photo.
type Draft = {
  id: number
  note: string
  key: string
  state: (status: 'saving' | 'saved' | 'failed') => void
  saved: (id: number, note: string) => void
}
const pending = new Map<number, Draft>()
const writing = new Map<number, Promise<void>>()
const timers = new Map<number, number>()
const key = (p: Photo) => 'birdhub.note.' + JSON.stringify([p.id, p.folderId, p.stem])

export function draftText(photo: Photo) {
  return pending.get(photo.id)?.note ?? localStorage.getItem(key(photo)) ?? photo.note
}

export function scheduleNote(photo: Photo, note: string, state: Draft['state'], saved: Draft['saved']) {
  const draft = { id: photo.id, note, key: key(photo), state, saved }
  pending.set(photo.id, draft)
  // Survives abrupt process shutdown, including a system quit during the debounce.
  try {
    localStorage.setItem(draft.key, note)
  } catch {
    /* SQLite still accepts the write. */
  }
  state('saving')
  clearTimeout(timers.get(photo.id))
  timers.set(
    photo.id,
    window.setTimeout(() => void flushNote(photo.id), 220),
  )
}

export function flushNote(id: number): Promise<void> {
  clearTimeout(timers.get(id))
  timers.delete(id)
  const active = writing.get(id)
  if (active) return active
  async function write() {
    while (pending.has(id)) {
      const draft = pending.get(id)!
      draft.state('saving')
      try {
        await invoke('save_note', { id, note: draft.note })
      } catch {
        if (pending.get(id) !== draft) continue
        draft.state('failed')
        return
      }
      if (pending.get(id) === draft) {
        pending.delete(id)
        localStorage.removeItem(draft.key)
        draft.saved(id, draft.note)
        draft.state('saved')
      }
    }
  }
  if (!pending.has(id)) return Promise.resolve()
  const task = write().finally(() => writing.delete(id))
  writing.set(id, task)
  return task
}

// A backup must include pending edits. Reopen any recoverable drafts left
// by an interrupted session before taking a snapshot or replacing records.
export async function prepareNotes(photos: Photo[], saved: Draft['saved']) {
  for (const photo of photos) {
    if (pending.has(photo.id)) continue
    const text = localStorage.getItem(key(photo))
    if (text !== null) scheduleNote(photo, text, () => {}, saved)
  }
  await Promise.all([...pending.keys()].map(flushNote))
  if (pending.size) throw new Error('有备注尚未保存，请先检查磁盘空间并重试。')
}

export function guardNotes(notify: (s: string) => void) {
  const win = getCurrentWindow()
  let closing = false
  const off = win.onCloseRequested(async (event) => {
    if (!pending.size) return
    event.preventDefault()
    if (closing) return
    closing = true
    await Promise.all([...pending.keys()].map(flushNote))
    if (!pending.size) await win.destroy()
    else notify('备注保存失败，草稿已保留。请检查磁盘后重试。')
    closing = false
  })
  return () => {
    void off.then((fn) => fn())
  }
}
