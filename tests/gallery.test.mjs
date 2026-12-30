import assert from 'node:assert/strict'
import test from 'node:test'
import { galleryLayout, revealPhoto, visibleRows } from '../src/galleryWindow.ts'

test('mounted rows stay bounded across long galleries and incomplete last rows', () => {
  for (const grid of [false, true]) {
    for (const width of [189, 610, 757, 1350]) {
      for (const count of [0, 1, 7, 3180, 3181, 100000]) {
        const layout = galleryLayout(count, width, grid, width < 740)
        const { columns, height, step } = layout
        const viewport = 615
        for (const scroll of [-80, 0, height * 0.6, height, height + 85]) {
          const { start, end, offset } = visibleRows(layout, scroll, viewport)
          assert.equal(start % columns, 0)
          assert.equal(offset, (start / columns) * step)
          assert.ok(start <= end && end <= count)
          assert.ok(end - start <= (Math.ceil(viewport / step) + 5) * columns)
          if (scroll >= height) assert.equal(end, count)
          if (scroll <= 0) assert.equal(start, 0)
        }
      }
    }
  }
})

test('returning from the viewer reveals the right photo after a large jump or resize', () => {
  for (const grid of [false, true]) {
    for (const width of [566, 757, 1125]) {
      const layout = galleryLayout(3181, width, grid, width < 740)
      const viewport = 440
      for (const index of [0, 1, 115, 1379, 3179, 3180]) {
        for (const y of [0, 10750, layout.height - viewport]) {
          const top = revealPhoto(layout, index, y, viewport)
          const { start, end } = visibleRows(layout, top, viewport)
          assert.ok(index >= start && index < end)
          const rowTop = Math.floor(index / layout.columns) * layout.step
          assert.ok(rowTop >= top && rowTop + layout.row <= top + viewport)
          assert.equal(revealPhoto(layout, index, top, viewport), top)
        }
      }
    }
  }
})
