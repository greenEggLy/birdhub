import assert from 'node:assert/strict'
import test from 'node:test'
import { fit, layout, magnify, maxZoom, nativeView, pan } from '../src/viewport.ts'

const frame = { width: 796, height: 576, dpr: 2 }
const portrait = { width: 1707, height: 2560 }
const original = { width: 4672, height: 7008 }
const horizontal = { width: 5184, height: 3888 }
const small = { width: 320, height: 240 }
function near(a, b) {
  assert.ok(Math.abs(a - b) < 1e-7, a + ' differs from ' + b)
}

test('drag works on both axes at fit, below fit and at native resolution', () => {
  for (const source of [small, portrait, original, horizontal]) {
    for (const start of [fit, magnify(fit, frame, source, 0.65), nativeView(fit, frame, source)]) {
      for (const delta of [
        { x: 90, y: 0 },
        { x: -63, y: 42 },
        { x: 100, y: -70 },
      ]) {
        const result = layout(pan(start, frame, source, delta), frame, source)
        near(result.x, delta.x)
        near(result.y, delta.y)
      }
    }
  }
})

test('cursor stays on the same feature while zooming after a drag', () => {
  const anchor = { x: -120, y: 95 }
  for (const source of [portrait, original, horizontal]) {
    const moved = pan(fit, frame, source, { x: 36, y: -45 })
    const before = layout(moved, frame, source)
    const zoom = magnify(moved, frame, source, 1.8, anchor)
    const after = layout(zoom, frame, source)
    near((anchor.x - before.x) / before.width, (anchor.x - after.x) / after.width)
    near((anchor.y - before.y) / before.height, (anchor.y - after.y) / after.height)
    const back = layout(magnify(zoom, frame, source, 1 / 1.8, anchor), frame, source)
    near(back.x, before.x)
    near(back.y, before.y)
  }
})

test('1:1 preserves the view center through source swap and display resize', () => {
  const moved = pan(magnify(fit, frame, portrait, 2), frame, portrait, { x: -69, y: 110 })
  const before = layout(moved, frame, portrait)
  const target = nativeView(moved, frame, portrait)
  for (const dpr of [1, 1.5, 2]) {
    const after = layout(target, { width: 1080, height: 720, dpr }, original)
    near(after.width * dpr, original.width)
    near(after.height * dpr, original.height)
    near(-after.x / after.width, -before.x / before.width)
    near(-after.y / after.height, -before.y / before.height)
  }
})

test('extreme zoom and pan leave a visible edge for recovery', () => {
  for (const source of [small, original]) {
    const wide = magnify(fit, frame, source, 10000)
    const tiny = magnify(fit, frame, source, 0.000001)
    assert.equal(wide.zoom, maxZoom)
    assert.ok(tiny.zoom > 0)
    for (const start of [tiny, wide]) {
      const moved = pan(start, frame, source, { x: -1000000, y: 1000000 })
      const image = layout(moved, frame, source)
      assert.ok(image.x + image.width / 2 > -frame.width / 2)
      assert.ok(image.y - image.height / 2 < frame.height / 2)
      const back = layout(pan(moved, frame, source, { x: 1, y: -1 }), frame, source)
      near(back.x, image.x + 1)
      near(back.y, image.y - 1)
    }
  }
})
