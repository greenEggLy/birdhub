import assert from 'node:assert/strict'
import test from 'node:test'
import { previewQueue } from '../src/previewQueue.ts'

test('a foreground preview joins in-flight work but never reuses another snapshot', async () => {
  const started = []
  const request = previewQueue(async (file, size) => { started.push(size); return file })
  const file = { id: 55 }
  const prefetch = request(file, 'annotate', 3)
  prefetch.release()
  const viewer = request(file, 'annotate', 0)
  assert.equal(viewer.result, prefetch.result)
  const detail = request(file, 'detail', 0)
  const restored = request({ id: 55 }, 'annotate', 0)
  assert.equal(await viewer.result, file)
  assert.equal(await detail.result, file)
  assert.notEqual(await restored.result, file)
  assert.deepEqual(started, ['annotate', 'detail', 'annotate'])
})

test('cancelled jobs leave the queue and a promoted prefetch overtakes thumbnails', async () => {
  const started = []
  const request = previewQueue(async (n) => { started.push(n); return n })
  const a = request(1, 'cover', 1)
  const b = request(2, 'cover', 1)
  const c = request(3, 'cover', 1)
  const cancel = request(4, 'cover', 1)
  cancel.release()
  const next = request(5, 'annotate', 3)
  const foreground = request(5, 'annotate', 0)
  next.release()
  assert.deepEqual(started, [1, 2])
  assert.equal(await cancel.result, undefined)
  assert.deepEqual(await Promise.all([a.result, b.result, c.result, foreground.result]), [1, 2, 3, 5])
  assert.deepEqual(started, [1, 2, 5, 3])
})

test('a failed preview releases its worker and allows a retry', async () => {
  let attempts = 0
  const request = previewQueue(async () => {
    if (!attempts++) throw new Error('unreadable')
    return 'ok'
  })
  await assert.rejects(request(7, 'annotate', 0).result, /unreadable/)
  assert.equal(await request(7, 'annotate', 0).result, 'ok')
})
