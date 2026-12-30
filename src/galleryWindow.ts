// One row has a fixed height at a given width, independent of file names,
// annotations and loading state. Keep the full scroll range even at the tail.
export function galleryLayout(count: number, width: number, grid: boolean, compact: boolean) {
  const gap = grid ? 23 : 0
  const minWidth = compact ? 175 : 208
  const columns = grid ? Math.max(1, Math.floor((width + 16) / (minWidth + 16))) : 1
  const tile = (width - (columns - 1) * 16) / columns
  // Grid: a 3:2 preview, 10px gap, three caption lines and 4px bottom padding.
  const row = grid ? Math.ceil((tile * 2) / 3) + 76 : 92
  const step = row + gap
  return { count, columns, row, step, height: Math.max(0, Math.ceil(count / columns) * step - gap) }
}

export type GalleryLayout = ReturnType<typeof galleryLayout>

export function visibleRows(layout: GalleryLayout, scroll: number, viewport: number) {
  const { height, step, count, columns } = layout
  const y = Math.max(0, Math.min(scroll, height - viewport))
  const first = Math.max(0, Math.floor(y / step) - 2)
  const end = Math.ceil((y + viewport) / step) + 2
  return { start: first * columns, end: Math.min(count, end * columns), offset: first * step }
}

export function revealPhoto(layout: GalleryLayout, index: number, scroll: number, viewport: number) {
  const top = Math.floor(index / layout.columns) * layout.step
  const bottom = top + layout.row
  if (top < scroll) return top
  if (bottom > scroll + viewport) return Math.max(top - viewport + layout.row, 0)
  return scroll
}
