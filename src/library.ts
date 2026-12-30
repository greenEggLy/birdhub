import { invoke } from '@tauri-apps/api/core'

export type Version = { id: number; name: string; format: string; bytes: number; issue: string | null }
export type Bird = {
  id: string
  zh: string
  english: string
  scientific: string
  featured: boolean
  cover: boolean
}
export type History = { recent: Bird[]; undoCount: number; review: Bird[] }
export type Photo = {
  id: number
  folderId: number
  stem: string
  birds: Bird[]
  note: string
  status: 'pending' | 'empty' | 'tagged'
  files: Version[]
}
export type Folder = { id: number; parentId: number | null; name: string; path: string; online: boolean }
export type Snapshot = { db: string; cache: string; folders: Folder[]; photos: Photo[]; history: History }
export type Changes = { marks: Pick<Photo, 'id' | 'birds' | 'status'>[]; history: History }
export type Edit =
  | { kind: 'add'; ids: number[]; speciesId: string }
  | { kind: 'remove'; id: number; speciesId: string }
  | { kind: 'copy'; id: number; previous: number }
  | { kind: 'empty'; id: number; value: boolean }
  | { kind: 'feature' | 'cover'; id: number; speciesId: string; value: boolean }
  | { kind: 'undo' }
export const applyEdit = (edit: Edit) => invoke<Changes>('annotate', { edit })
export type SearchScope = 'picker' | 'collected' | 'full'
export const findBirds = (term: string, scope: SearchScope) => invoke<Bird[]>('find_birds', { term, scope })
export type Report = {
  selected: number | null
  added: number
  updated: number
  scanned: number
  skipped: number
  offline: number
}
export type Filter = 'all' | 'pending' | 'issues'
export type Sort = 'name' | 'reverse' | 'folder' | 'recent'
export type Node = Folder & { children: Node[]; total: number; done: number; parents: number[] }

export const getSnapshot = () => invoke<Snapshot>('snapshot')
export const pickFolder = () => invoke<Report | null>('import_folder')
export const rescan = (folderId: number | null, verify: boolean) =>
  invoke<Report>('rescan', { folderId, verify })
export const reveal = (fileId: number | null) => invoke<void>('reveal', { fileId })
export const collator = new Intl.Collator('zh-CN', { numeric: true })
export const statusNames = { pending: '未处理', empty: '已留空', tagged: '已标注' }
export const filterNames = { all: '全部照片', pending: '未处理', issues: '文件异常' }
export const humanSize = (bytes: number) =>
  bytes < 1048576 ? Math.ceil(bytes / 1024) + ' KB' : (bytes / 1048576).toFixed(1) + ' MB'
export function shortPath(path: string) {
  return path.replace(/^\\\\\?\\/, '')
}

export function buildIndex(data: Snapshot) {
  const folders = new Map<number, Node>()
  for (const f of data.folders) {
    folders.set(f.id, { ...f, path: shortPath(f.path), children: [], total: 0, done: 0, parents: [] })
  }
  const roots: Node[] = []
  for (const node of folders.values()) {
    const parent = node.parentId === null ? null : folders.get(node.parentId)
    ;(parent?.children ?? roots).push(node)
  }
  function visit(nodes: Node[], parent?: Node) {
    nodes.sort((a, b) => collator.compare(a.name, b.name))
    for (const node of nodes) {
      node.parents = [...(parent?.parents || []), node.id]
      if (parent && !parent.online) node.online = false
      visit(node.children, node)
    }
  }
  visit(roots)
  let done = 0
  let issues = 0
  let files = 0
  const problemIds = new Set<number>()
  for (const p of data.photos) {
    const node = folders.get(p.folderId)!
    files += p.files.length
    const complete = p.status !== 'pending'
    if (complete) done++
    if (!node.online || p.files.some((f) => f.issue)) {
      issues++
      problemIds.add(p.id)
    }
    for (const id of node.parents) {
      const f = folders.get(id)!
      f.total++
      if (complete) f.done++
    }
  }
  return { folders, roots, done, files, issues, problemIds }
}
