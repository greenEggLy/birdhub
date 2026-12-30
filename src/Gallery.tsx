import { useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode, type Ref } from 'react'
import { flushSync } from 'react-dom'
import { galleryLayout, revealPhoto, visibleRows } from './galleryWindow'
import type { Photo } from './library'

export type GalleryHandle = { focusPhoto: (id: number) => void }

type Props = {
  ref: Ref<GalleryHandle>
  photos: Photo[]
  grid: boolean
  active: boolean
  children: (photo: Photo) => ReactNode
}

export function Gallery({ ref, photos, grid, active, children }: Props) {
  const viewport = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0, compact: false })
  const [top, setTop] = useState(0)
  const [target, setTarget] = useState<number>()
  const layout = galleryLayout(photos.length, size.width, grid, size.compact)
  const range = visibleRows(layout, top, size.height)

  useLayoutEffect(() => {
    if (!active) return
    const box = viewport.current!
    const area = content.current!
    function measure() {
      // The parent is hidden while a photo is open. Keep the last useful size.
      if (!box.clientHeight || !area.clientWidth) return
      const width = area.clientWidth
      const height = box.clientHeight
      const compact = window.matchMedia('(max-width: 990px)').matches
      setSize(old => old.width === width && old.height === height && old.compact === compact
        ? old : { width, height, compact })
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(box)
    return () => observer.disconnect()
  }, [active])

  // Keep the first visible photo in view when the window changes columns.
  const anchor = useRef(0)
  useLayoutEffect(() => {
    const box = viewport.current!
    if (!size.width || !box.clientHeight) return
    const y = Math.floor(anchor.current / layout.columns) * layout.step
    box.scrollTop = Math.min(y, Math.max(0, box.scrollHeight - box.clientHeight))
    setTop(box.scrollTop)
  }, [layout.columns, layout.step, size.width])

  useImperativeHandle(ref, () => ({ focusPhoto: setTarget }), [])
  useLayoutEffect(() => {
    if (target === undefined || !size.width) return
    const index = photos.findIndex(photo => photo.id === target)
    if (index >= 0) {
      const box = viewport.current!
      const y = revealPhoto(layout, index, box.scrollTop, box.clientHeight - 4)
      box.scrollTop = y
      setTop(box.scrollTop)
      // An offscreen target is mounted by the next layout pass.
      if (index < range.start || index >= range.end) return
      document.getElementById('photo-' + target)?.focus({ preventScroll: true })
    }
    setTarget(undefined)
  }, [target, size, photos, range.start, range.end, layout])

  return (
    <div
      className="gallery"
      ref={viewport}
      onScroll={e => {
        if (!active) return
        const y = Math.max(0, e.currentTarget.scrollTop)
        anchor.current = Math.floor(y / layout.step) * layout.columns
        const next = visibleRows(layout, y, size.height)
        if (next.start === range.start && next.end === range.end) return
        // A scrollbar jump can skip the entire overscan area. Mount the new
        // rows before this paint, but let ordinary wheel events stay batched.
        if (next.start >= range.end || next.end <= range.start) flushSync(() => setTop(y))
        else setTop(y)
      }}
    >
      <div
        ref={content}
        className={grid ? 'cards' : 'rows'}
        style={{
          height: layout.height,
          paddingTop: range.offset,
          gridAutoRows: layout.row,
          gridTemplateColumns: 'repeat(' + layout.columns + ', minmax(0, 1fr))',
        }}
      >
        {size.width > 0 && photos.slice(range.start, range.end).map(children)}
      </div>
    </div>
  )
}
