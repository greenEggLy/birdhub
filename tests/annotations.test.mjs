import assert from 'node:assert/strict'
import test from 'node:test'
import { isComposing, normalizeBird, selectPhotos } from '../src/annotationLogic.ts'

const ids = [51, 25, 68, 12, 99]

test('Shift selects and contracts ranges in displayed order, keeping the initial anchor', () => {
  const backwards = selectPhotos(ids, [12], 12, 0, false, true)
  assert.deepEqual(backwards, { anchor: 12, ids: [51, 25, 68, 12], focus: 51 })
  const shrink = selectPhotos(ids, backwards.ids, backwards.anchor, 2, false, true)
  assert.deepEqual(shrink.ids, [68, 12])
  assert.deepEqual(selectPhotos(ids, shrink.ids, shrink.anchor, 4, false, true).ids, [12, 99])
})

test('toggle and combined range selection never duplicate photos or leave focus unselected', () => {
  const pick = selectPhotos(ids, [51], 51, 3, true, false)
  assert.deepEqual(pick, { anchor: 12, ids: [51, 12], focus: 12 })
  assert.deepEqual(selectPhotos(ids, pick.ids, pick.anchor, 2, true, true).ids, [51, 12, 68])
  const remove = selectPhotos(ids, pick.ids, pick.anchor, 3, true, false)
  assert.deepEqual(remove, { anchor: 51, ids: [51], focus: 51 })
  assert.deepEqual(selectPhotos(ids, remove.ids, remove.anchor, 0, true, false), remove)
  assert.deepEqual(selectPhotos(ids, pick.ids, pick.anchor, 4, false, false).ids, [99])
})

test('search treats tone marks, punctuation, wide letters and umlaut spellings consistently', () => {
  assert.equal(normalizeBird(' 样例 鸟  '), '样例鸟')
  assert.equal(normalizeBird('ＢＴＢ'), 'btb')
  assert.equal(normalizeBird('Bái-tóu bēi'), 'baitoubei')
  assert.equal(normalizeBird('Light-vented Bulbul'), 'lightventedbulbul')
  for (const text of ['LÜ', 'lǜ', 'Lu:', 'lv', 'lu\u0308\u0300']) assert.equal(normalizeBird(text), 'lv')
})

test('shortcuts defer to both standard and WebView IME events', () => {
  assert.equal(isComposing({ isComposing: true, keyCode: 13 }), true)
  assert.equal(isComposing({ isComposing: false, keyCode: 229 }), true)
  assert.equal(isComposing({ isComposing: false, keyCode: 13 }), false)
})
