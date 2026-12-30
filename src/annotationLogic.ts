// Some WebViews mark the final key used for IME selection only with keyCode.
export function isComposing(event: Pick<KeyboardEvent, 'isComposing' | 'keyCode'>) {
  return event.isComposing || event.keyCode === 229
}

// Mirror the catalogue builder, including its convention for ü and tone marks.
export function normalizeBird(text: string) {
  return text
    .normalize('NFKC')
    .toLowerCase()
    .replace(/u:|[üǖǘǚǜ]/g, 'v')
    .normalize('NFD')
    .replace(/[^\p{L}\p{N}]/gu, '')
}

// A plain click focuses one photo. A range uses the last single/toggle click
// as its anchor even when the user extends it backwards.
export function selectPhotos(
  ids: number[],
  selected: number[],
  anchor: number,
  index: number,
  toggle: boolean,
  range: boolean,
) {
  const id = ids[index]
  if (range) {
    const start = Math.max(0, ids.indexOf(anchor))
    const block = ids.slice(Math.min(start, index), Math.max(start, index) + 1)
    return { anchor, ids: toggle ? Array.from(new Set([...selected, ...block])) : block, focus: id }
  }
  if (toggle) {
    const group = selected.includes(id) ? selected.filter((n) => n !== id) : [...selected, id]
    if (group.length) {
      const focus = group.includes(id) ? id : group[group.length - 1]
      return { anchor: focus, ids: group, focus }
    }
  }
  return { anchor: id, ids: [id], focus: id }
}
