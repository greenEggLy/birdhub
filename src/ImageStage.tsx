import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { ImageOff, Maximize, Minus, Plus, Scan } from 'lucide-react'
import type { Version } from './library'
import { isComposing } from './annotationLogic'
import { usePreview, type ImageResult } from './Preview'
import { fit, layout, magnify, maxZoom, nativeView, origin, pan, type Frame, type Point } from './viewport'

function relativePoint(el: HTMLElement, event: PointEvent) {
  const rect = el.getBoundingClientRect()
  return { x: event.clientX - rect.left - rect.width / 2, y: event.clientY - rect.top - rect.height / 2 }
}
type PointEvent = { clientX: number; clientY: number }
type PinchEvent = Event & PointEvent & { scale: number }

export function ImageStage({ preview, files }: { preview: ImageResult; files: Version[] }) {
  const canvas = useRef<HTMLDivElement>(null)
  const drag = useRef<{ id: number; x: number; y: number } | null>(null)
  const [frame, setFrame] = useState<Frame>({ width: 1, height: 1, dpr: window.devicePixelRatio })
  const [view, setView] = useState(fit)
  const [wantDetail, setWantDetail] = useState(false)
  const [failed, setFailed] = useState('')
  const detail = usePreview(files, 'detail', wantDetail, preview.version.id, 0)
  const original = wantDetail && detail?.image && detail.image.url !== failed ? detail.image : null
  const image = original ?? preview
  const box = layout(view, frame, image)
  const broken = failed === image.url

  useLayoutEffect(() => {
    const el = canvas.current!
    const measure = () => {
      if (el.clientWidth && el.clientHeight)
        setFrame({ width: el.clientWidth, height: el.clientHeight, dpr: window.devicePixelRatio })
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    window.addEventListener('resize', measure)
    return () => {
      observer.disconnect()
      window.removeEventListener('resize', measure)
    }
  }, [])

  const reset = useCallback(() => {
    setWantDetail(false)
    setView(fit)
  }, [])
  const oneToOne = useCallback(() => {
    setWantDetail(true)
    setView((v) => nativeView(v, frame, image))
  }, [frame, image])
  const zoomBy = useCallback(
    (factor: number, point: Point = origin) => {
      setView((v) => magnify(v, frame, image, factor, point))
    },
    [frame, image],
  )

  useEffect(() => {
    const el = canvas.current!
    function wheel(e: WheelEvent) {
      e.preventDefault()
      if (!e.deltaY) return
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? el.clientHeight : 1
      const delta = e.deltaY * unit * (e.ctrlKey ? 0.01 : 0.0025)
      zoomBy(Math.exp(-Math.max(-0.5, Math.min(0.5, delta))), relativePoint(el, e))
    }
    // macOS WebKit delivers trackpad pinch as gesture events instead of Ctrl+wheel.
    let pinchScale = 1
    function pinch(event: Event) {
      event.preventDefault()
      const e = event as PinchEvent
      if (e.type === 'gesturestart') pinchScale = 1
      if (e.type === 'gesturechange' && e.scale > 0) {
        zoomBy(e.scale / pinchScale, Number.isFinite(e.clientX) ? relativePoint(el, e) : origin)
        pinchScale = e.scale
      }
    }
    const gestures = ['gesturestart', 'gesturechange', 'gestureend']
    el.addEventListener('wheel', wheel, { passive: false })
    for (const name of gestures) el.addEventListener(name, pinch, { passive: false })
    return () => {
      el.removeEventListener('wheel', wheel)
      for (const name of gestures) el.removeEventListener(name, pinch)
    }
  }, [zoomBy])

  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        e.altKey ||
        isComposing(e) ||
        (e.target instanceof HTMLElement && e.target.closest('input,textarea,select,[contenteditable]'))
      )
        return
      if (e.key === '+' || e.key === '=') zoomBy(1.25)
      else if (e.key === '-') zoomBy(0.8)
      else if (e.key === '0') reset()
      else if (e.key === '1' && !e.metaKey && !e.ctrlKey) oneToOne()
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [reset, oneToOne, zoomBy])

  const label = original
    ? '原尺寸'
    : !wantDetail
      ? '预览'
      : detail?.error || detail?.image
        ? '原尺寸加载失败，使用预览'
        : '正在加载原尺寸…'

  return (
    <div className="stage">
      <div
        className="canvas interactive"
        ref={canvas}
        aria-label="拖动平移，滚轮缩放"
        onPointerDown={(e) => {
          if (e.button !== 0 || !e.isPrimary) return
          e.currentTarget.setPointerCapture(e.pointerId)
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY }
        }}
        onPointerMove={(e) => {
          const last = drag.current
          if (last?.id !== e.pointerId) return
          const delta = { x: e.clientX - last.x, y: e.clientY - last.y }
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY }
          setView((v) => pan(v, frame, image, delta))
        }}
        onLostPointerCapture={(e) => {
          if (drag.current?.id === e.pointerId) drag.current = null
        }}
      >
        {broken ? (
          <div className="unavailable">
            <ImageOff />
            无法显示预览
          </div>
        ) : (
          <img
            draggable={false}
            src={image.url}
            alt={image.version.name}
            onError={() => setFailed(image.url)}
            style={{
              width: box.width,
              height: box.height,
              transform:
                'translate3d(' + (box.x - box.width / 2) + 'px, ' + (box.y - box.height / 2) + 'px, 0)',
            }}
          />
        )}
      </div>
      <div className="zoom-tools">
        <span className="format">{image.version.format}</span>
        <span className="flex-1 truncate">{label}</span>
        <button
          title="适应窗口 (0)"
          aria-pressed={!wantDetail && view.zoom === null && !view.x && !view.y}
          onClick={reset}
        >
          <Maximize />
          适应
        </button>
        <button title="原始像素 (1)" aria-pressed={!!original && box.zoom === 1} onClick={oneToOne}>
          <Scan />
          1:1
        </button>
        <span className="divider" />
        <button title="缩小 (-)" disabled={box.zoom <= box.minZoom} onClick={() => zoomBy(0.8)}>
          <Minus />
        </button>
        <span className="percentage">{Math.round(box.zoom * 100)}%</span>
        <button title="放大 (+)" disabled={box.zoom >= maxZoom} onClick={() => zoomBy(1.25)}>
          <Plus />
        </button>
      </div>
    </div>
  )
}
