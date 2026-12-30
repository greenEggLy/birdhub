import type { Bird, Photo } from './library'

export type Taxon = {
  seq: number
  parent: number | null
  rank: 'order' | 'family' | 'genus' | 'species'
  id: string | null
  scientific: string
  zh: string | null
  english: string | null
  extinction: string | null
  china: boolean
}
export type Classification = { release: string; taxa: Taxon[] }
export type Entry = { photo: Photo; tag: Bird }
export type Branch = Taxon & {
  children: Branch[]
  ancestors: Branch[]
  total: number
}
export type Tree = ReturnType<typeof makeTree>
export const rankLabels = { order: '目', family: '科', genus: '属', species: '种' }
export const label = (b: Taxon) => b.zh || b.english || b.scientific

// Each photo already represents all same-stem file versions. The same photo
// can occur in different species, with a different feature and cover flag.
export function albumsFor(photos: Photo[]) {
  const albums = new Map<string, Entry[]>()
  for (const photo of photos) {
    for (const tag of photo.birds) {
      const items = albums.get(tag.id) ?? []
      items.push({ photo, tag })
      albums.set(tag.id, items)
    }
  }
  for (const entries of albums.values())
    entries.sort((a, b) => Number(b.tag.featured) - Number(a.tag.featured) || a.photo.id - b.photo.id)
  return albums
}

export function coverOf(entries: Entry[], available: (p: Photo) => boolean) {
  return entries.find((e) => e.tag.cover) ?? entries.find((e) => available(e.photo)) ?? entries[0]
}

// The catalogue guarantees parents precede children. Only nodes with at
// least one species in scope participate in the tree or its denominators.
export function makeTree(taxa: Taxon[], chinaOnly: boolean) {
  const nodes = new Map<number, Branch>()
  const species = new Map<string, Branch>()
  const roots: Branch[] = []
  for (const t of taxa) {
    if (t.id && chinaOnly && !t.china) continue
    const parent = t.parent === null ? undefined : nodes.get(t.parent)
    const ancestors = parent ? [...parent.ancestors, parent] : []
    const node: Branch = { ...t, ancestors, children: [], total: 0 }
    nodes.set(t.seq, node)
    if (parent) parent.children.push(node)
    else roots.push(node)
    if (t.id) {
      species.set(t.id, node)
      node.total = 1
      for (const n of ancestors) n.total++
    }
  }
  return { roots, nodes, species }
}

// Keep private counts separate from immutable catalogue data.
export function countsFor(tree: Tree, albums: Map<string, Entry[]>) {
  const counts = new Map<number, number>()
  let total = 0
  for (const id of albums.keys()) {
    const leaf = tree.species.get(id)
    if (!leaf) continue
    total++
    counts.set(leaf.seq, 1)
    for (const n of leaf.ancestors) counts.set(n.seq, (counts.get(n.seq) ?? 0) + 1)
  }
  return { counts, total }
}

const pinyin = new Intl.Collator('zh-CN-u-co-pinyin')
export function speciesList(
  tree: Tree,
  albums: Map<string, Entry[]>,
  full: boolean,
  branch: Branch | undefined,
  matches: Bird[] | undefined,
  byName: boolean,
) {
  // Searches span the current collection/catalogue, even within a branch.
  const result: Branch[] = []
  if (matches) {
    for (const b of matches) {
      const item = tree.species.get(b.id)
      if (item && (full || albums.has(b.id))) result.push(item)
    }
    return result
  }
  for (const [id, item] of tree.species) {
    if ((!full && !albums.has(id)) || (branch && !item.ancestors.includes(branch))) continue
    result.push(item)
  }
  if (byName) result.sort((a, b) => pinyin.compare(label(a), label(b)) || a.seq - b.seq)
  return result
}
