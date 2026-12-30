import assert from 'node:assert/strict'
import test, { afterEach } from 'node:test'
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks'
import { draftText, flushNote, scheduleNote, prepareNotes } from '../src/notes.ts'

globalThis.window = { setTimeout }
const storage = new Map()
Object.defineProperty(globalThis, 'localStorage', {
  value: {
    setItem: (key, value) => storage.set(key, value),
    getItem: (key) => storage.get(key) ?? null,
    removeItem: (key) => storage.delete(key),
  },
  configurable: true,
})
afterEach(() => {
  clearMocks()
  storage.clear()
})

const a = { id: 1, stem: 'TEST', folderId: 1, note: '旧备注' }
const b = { id: 2, stem: 'TEST', folderId: 2, note: '' }

test('backup waits for pending and recovered notes, and refuses to proceed on write failure', async () => {
  const updates = []
  const saved = (id, note) => updates.push([id, note])
  storage.set('birdhub.note.' + JSON.stringify([a.id, a.folderId, a.stem]), '重启前的草稿')
  scheduleNote(b, '刚输入', () => {}, saved)
  mockIPC(() => Promise.reject(new Error('disk full')))
  await assert.rejects(prepareNotes([a, b], saved), /备注尚未保存/)
  assert.equal(storage.size, 2)
  mockIPC(() => {})
  await prepareNotes([a, b], saved)
  assert.deepEqual(updates.sort(), [[1, '重启前的草稿'], [2, '刚输入']])
  assert.equal(storage.size, 0)
})

test('in-flight edits are serialized per photo and a different photo can finish first', async () => {
  const first = Promise.withResolvers()
  const requests = []
  const saved = []
  const change = (p, value) => scheduleNote(p, value, () => {}, (id, text) => saved.push([id, text]))
  mockIPC((cmd, args) => {
    assert.equal(cmd, 'save_note')
    requests.push([args.id, args.note])
    if (requests.length === 1) return first.promise
  })
  change(a, '初稿')
  const wait = flushNote(a.id)
  change(a, '修改')
  change(a, '完成\n第二行')
  change(b, '另一张')
  assert.equal(flushNote(a.id), wait)
  await flushNote(b.id)
  assert.deepEqual(saved, [[2, '另一张']])
  assert.equal(draftText(a), '完成\n第二行')
  first.resolve()
  await wait
  assert.deepEqual(requests, [[1, '初稿'], [2, '另一张'], [1, '完成\n第二行']])
  assert.deepEqual(saved, [[2, '另一张'], [1, '完成\n第二行']])
  assert.equal(storage.size, 0)
})

test('failed writes retain the draft, including explicit clearing, until retry succeeds', async () => {
  const status = []
  let saved
  mockIPC(() => Promise.reject(new Error('disk full')))
  scheduleNote(a, '', (s) => status.push(s), (_, text) => { saved = text })
  await flushNote(a.id)
  assert.equal(status.at(-1), 'failed')
  assert.equal(saved, undefined)
  assert.equal(draftText(a), '')
  assert.equal(storage.size, 1)
  mockIPC(() => {})
  await flushNote(a.id)
  assert.equal(status.at(-1), 'saved')
  assert.equal(saved, '')
  assert.equal(storage.size, 0)
})
