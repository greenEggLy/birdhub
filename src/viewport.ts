// The center is stored in image fractions. It survives the swap from a
// camera preview to a larger source, including a change of pixel density.
export type Point = { x: number; y: number }
export type Bounds = { width: number; height: number }
export type Frame = Bounds & { dpr: number }
export type View = Point & { zoom: number | null }
export const fit: View = { x: 0, y: 0, zoom: null }
export const origin: Point = { x: 0, y: 0 }
export const maxZoom = 8
const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, n))

// Allow movement even when the whole image fits. Keep enough in view to grab it again.
function limit(n: number, length: number, available: number) {
  const edge = (length + available) / 2 - Math.min(48, length / 2, available / 2)
  return clamp(n, -edge, edge)
}

export function layout(view: View, frame: Frame, source: Bounds) {
  const fitted = Math.min(
    1,
    (frame.width * frame.dpr) / source.width,
    (frame.height * frame.dpr) / source.height,
  )
  const minZoom = Math.min(0.05, fitted / 2)
  const zoom = clamp(view.zoom ?? fitted, minZoom, maxZoom)
  const width = (source.width * zoom) / frame.dpr
  const height = (source.height * zoom) / frame.dpr
  return {
    width,
    height,
    zoom,
    minZoom,
    x: limit(view.x * width, width, frame.width),
    y: limit(view.y * height, height, frame.height),
  }
}

export function pan(view: View, frame: Frame, image: Bounds, delta: Point): View {
  const box = layout(view, frame, image)
  return {
    x: limit(box.x + delta.x, box.width, frame.width) / box.width,
    y: limit(box.y + delta.y, box.height, frame.height) / box.height,
    zoom: view.zoom,
  }
}

// All pointer coordinates are relative to the center of the canvas.
export function magnify(view: View, frame: Frame, image: Bounds, factor: number, anchor = origin): View {
  const box = layout(view, frame, image)
  const zoom = clamp(box.zoom * factor, box.minZoom, maxZoom)
  const ratio = zoom / box.zoom
  const x = anchor.x + (box.x - anchor.x) * ratio
  const y = anchor.y + (box.y - anchor.y) * ratio
  return {
    zoom,
    x: limit(x, box.width * ratio, frame.width) / (box.width * ratio),
    y: limit(y, box.height * ratio, frame.height) / (box.height * ratio),
  }
}

export function nativeView(view: View, frame: Frame, image: Bounds): View {
  const box = layout(view, frame, image)
  return {
    x: clamp(box.x / box.width, -0.5, 0.5),
    y: clamp(box.y / box.height, -0.5, 0.5),
    zoom: 1,
  }
}
