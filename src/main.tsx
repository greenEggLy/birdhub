import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { listen } from '@tauri-apps/api/event'
import {
  AlertTriangle,
  ArrowDownAZ,
  ArrowRight,
  BookOpen,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CircleDashed,
  Settings2,
  FileWarning,
  Folder,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Images,
  Layers,
  LayoutGrid,
  List,
  LoaderCircle,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  X,
} from 'lucide-react'
import {
  buildIndex,
  collator,
  filterNames,
  getSnapshot,
  pickFolder,
  rescan,
  statusNames,
  type Filter,
  type Changes,
  type Node,
  type Photo,
  type Snapshot,
  type Sort,
} from './library'
import { Gallery, type GalleryHandle } from './Gallery'
import { Thumbnail } from './Preview'
import { Viewer } from './Viewer'
import { Atlas, resetCatalogue } from './Atlas'
import { Settings, type SettingsTab } from './Settings'
import { guardNotes } from './notes'
import { isComposing } from './annotationLogic'
import { useBirdSearch } from './useBirdSearch'
import logo from './mark.svg'
import landscape from './landscape.svg'
import './style.css'
import './viewer.css'
import './annotations.css'
import './atlas.css'
import './settings.css'

const filterIcons = { all: Images, pending: CircleDashed, issues: FileWarning }
const empty: Snapshot = {
  folders: [],
  photos: [],
  db: '',
  cache: '',
  history: { recent: [], undoCount: 0, review: [] },
}
const stored = (name: string) => localStorage.getItem('birdhub.' + name)
const save = (name: string, value: string | number) => localStorage.setItem('birdhub.' + name, String(value))

function Branch({
  node,
  active,
  choose,
  depth = 0,
}: {
  node: Node
  active: number | null
  choose: (id: number) => void
  depth?: number
}) {
  const [expanded, setExpanded] = useState(() => depth < 1 || stored('open.' + node.id) === '1')
  return (
    <>
      <div
        className={'branch ' + (active === node.id ? 'active' : '')}
        style={{ paddingLeft: 5 + depth * 14 }}
      >
        {node.children.length ? (
          <button
            className="toggle"
            aria-label={expanded ? '折叠目录' : '展开目录'}
            aria-expanded={expanded}
            onClick={() => {
              save('open.' + node.id, +!expanded)
              setExpanded(!expanded)
            }}
          >
            {expanded ? <ChevronDown /> : <ChevronRight />}
          </button>
        ) : (
          <span className="toggle" />
        )}
        <button
          className="folder"
          title={node.path + '\n已处理 ' + node.done + ' 张，剩余 ' + (node.total - node.done) + ' 张'}
          onClick={() => choose(node.id)}
        >
          {!node.online ? (
            <AlertTriangle className="warn" />
          ) : active === node.id ? (
            <FolderOpen />
          ) : (
            <Folder />
          )}
          <span className="truncate">{node.name}</span>
          <small>
            {node.done}/{node.total}
          </small>
        </button>
      </div>
      {expanded &&
        node.children.map((child) => (
          <Branch key={child.id} node={child} depth={depth + 1} active={active} choose={choose} />
        ))}
    </>
  )
}

function App() {
  const [atlas, setAtlas] = useState(true)
  const [data, setData] = useState<Snapshot>(empty)
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState('')
  const [progress, setProgress] = useState(0)
  const [fatal, setFatal] = useState('')
  const [message, setMessage] = useState('')
  const [warning, setWarning] = useState(false)
  const [folderId, setFolder] = useState<number | null>(Number(stored('folder')) || null)
  const [filter, setFilter] = useState<Filter>('all')
  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<Sort>('name')
  const [grid, setGrid] = useState(stored('layout') !== 'list')
  const [viewer, setViewer] = useState<number>()
  const [sequence, setSequence] = useState<number[]>([])
  const [last, setLast] = useState(Number(stored('last')))
  const [info, setInfo] = useState<SettingsTab>()
  const [generation, setGeneration] = useState(0)
  const input = useRef<HTMLInputElement>(null)
  const gallery = useRef<GalleryHandle>(null)
  const notifyTimer = useRef<number>(0)

  function notify(msg: string, problem = true) {
    setMessage(msg)
    setWarning(problem)
    window.clearTimeout(notifyTimer.current)
    notifyTimer.current = window.setTimeout(() => setMessage(''), 5000)
  }
  function load() {
    setFatal('')
    setLoading(true)
    getSnapshot()
      .then(setData)
      .catch((e) => setFatal(String(e)))
      .finally(() => setLoading(false))
  }
  useEffect(() => {
    load()
    const unlisten = listen<number>('scan-progress', (e) => setProgress(e.payload))
    return () => {
      void unlisten.then((off) => off())
    }
  }, [])
  useEffect(() => guardNotes(notify), [])
  const savedNote = useCallback((id: number, note: string) => {
    setData((d) => ({ ...d, photos: d.photos.map((p) => (p.id === id ? { ...p, note } : p)) }))
  }, [])
  function commit(changes: Changes) {
    const marks = new Map(changes.marks.map((m) => [m.id, m]))
    setData((d) => ({
      ...d,
      history: changes.history,
      photos: d.photos.map((p) => (marks.has(p.id) ? { ...p, ...marks.get(p.id)! } : p)),
    }))
  }
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (atlas || viewer !== undefined || info || isComposing(e)) return
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        input.current?.focus()
      }
      if (e.key === 'Escape') {
        setSearch('')
        input.current?.blur()
      }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  }, [atlas, viewer, info])
  const index = useMemo(() => buildIndex(data), [data])
  const active = folderId ? index.folders.get(folderId) : undefined
  const total = active?.total ?? data.photos.length
  const done = active?.done ?? index.done
  const hasLibrary = !!index.roots.length
  const counts = { all: data.photos.length, pending: data.photos.length - index.done, issues: index.issues }
  const matches = useBirdSearch(search, 'collected', data.history)
  const photos = useMemo(() => {
    const query = search.trim().toLowerCase()
    const birdIds = new Set(matches.hits.map((b) => b.id))
    const rows = data.photos.filter((p) => {
      const f = index.folders.get(p.folderId)!
      return (
        (!active || f.parents.includes(active.id)) &&
        (filter === 'all' || (filter === 'issues' ? index.problemIds.has(p.id) : p.status === 'pending')) &&
        (!query ||
          p.birds.some(
            (b) =>
              birdIds.has(b.id) ||
              b.zh.includes(query) ||
              b.english.toLowerCase().includes(query) ||
              b.scientific.toLowerCase().includes(query),
          ) ||
          p.files.some((v) => v.name.toLowerCase().includes(query)) ||
          f.path.toLowerCase().includes(query))
      )
    })
    return rows.sort((a, b) => {
      if (sort === 'recent') return b.id - a.id
      const name = collator.compare(a.stem, b.stem)
      const folder = collator.compare(
        index.folders.get(a.folderId)!.path,
        index.folders.get(b.folderId)!.path,
      )
      return sort === 'folder' ? folder || name : (sort === 'reverse' ? -name : name) || folder
    })
  }, [data, index, active, search, filter, sort, matches.hits])
  // A mark can change the pending filter. Keep the current browsing order
  // until the user leaves the viewer so the next photo isn't skipped.
  const session = useMemo(() => {
    const byId = new Map(data.photos.map((p) => [p.id, p]))
    return sequence.map((id) => byId.get(id)!).filter(Boolean)
  }, [sequence, data.photos])
  const current = session.findIndex((p) => p.id === viewer)
  const resume = photos.find((p) => p.id === last)

  function choose(id: number | null, mode: Filter = 'all') {
    setFolder(id)
    save('folder', id || 0)
    setFilter(mode)
    setSearch('')
  }
  function open(photo: Photo, list = photos) {
    if (viewer === undefined) setSequence(list.map((p) => p.id))
    setViewer(photo.id)
    if (atlas) return
    setLast(photo.id)
    save('last', photo.id)
  }
  function close() {
    setViewer(undefined)
    setSequence([])
    requestAnimationFrame(() => {
      if (!atlas && viewer !== undefined) return gallery.current?.focusPhoto(viewer)
      const el = document.getElementById('atlas-photo-' + viewer)
      el?.focus({ preventScroll: true })
      el?.scrollIntoView({ block: 'nearest' })
    })
  }
  async function scan(action: 'pick' | 'refresh' | 'verify') {
    if (busy) return
    setBusy(action === 'pick' ? '导入目录' : action === 'verify' ? '检查原文件' : '重新扫描')
    setProgress(0)
    try {
      const report = await (action === 'pick'
        ? pickFolder()
        : rescan(active?.id ?? null, action === 'verify'))
      if (!report) return
      const next = await getSnapshot()
      setGeneration((n) => n + 1)
      setData(next)
      if (report.selected) choose(report.selected)
      const alerts = [
        report.offline && report.offline + ' 个目录离线',
        report.skipped && '跳过 ' + report.skipped + ' 项',
      ].filter(Boolean)
      notify(
        ['扫描了 ' + report.scanned + ' 个文件', '新增 ' + report.added + ' 张照片', ...alerts].join('  ·  '),
        alerts.length > 0,
      )
    } catch (e) {
      notify('操作失败，' + String(e))
    } finally {
      setBusy('')
    }
  }
  const title = active?.name || filterNames[filter]
  const action = (kind: 'pick' | 'refresh' | 'verify') => () => void scan(kind)
  const navigation = (
    <>
      <div className="brand">
        <img src={logo} alt="" />
        BirdHub
      </div>
      <nav className="sections" aria-label="工作区">
        <button aria-pressed={atlas} disabled={!!busy} onClick={() => setAtlas(true)}>
          <BookOpen />
          我的图鉴
        </button>
        <button aria-pressed={!atlas} onClick={() => setAtlas(false)}>
          <Images />
          照片管理
          <small>{counts.all}</small>
        </button>
      </nav>
    </>
  )
  const storage = (
    <>
      {!!data.history.review.length && (
        <button className="review-link" onClick={() => setInfo('catalogue')} disabled={!!busy || loading}>
          <AlertTriangle />
          待核对 {data.history.review.length} 种<ChevronRight />
        </button>
      )}
      <button className="storage" onClick={() => setInfo('backup')} disabled={!!busy || loading}>
        <Settings2 />
        设置
        <ChevronRight />
      </button>
    </>
  )
  function refreshed(next: Snapshot, restored: boolean) {
    resetCatalogue()
    if (restored) {
      choose(null)
      setLast(0)
      save('last', 0)
    }
    setData(next)
    setFatal('')
    setGeneration((n) => n + 1)
  }
  return (
    <>
      {atlas && (
        <div className="workspace atlas" hidden={current >= 0}>
          <Atlas
            key={generation}
            data={data}
            folders={index.folders}
            navigation={navigation}
            storage={storage}
            active={current < 0 && !info}
            open={open}
            manage={() => {
              choose(null, counts.pending ? 'pending' : 'all')
              setAtlas(false)
            }}
            loading={loading}
            fatal={fatal}
            reload={load}
            notify={notify}
            commit={commit}
          />
        </div>
      )}
      <div className="workspace" hidden={atlas || current >= 0}>
        <aside className="sidebar">
          {!atlas && navigation}
          {hasLibrary && (
            <button className="primary import" disabled={!!busy} onClick={action('pick')}>
              <FolderPlus />
              导入目录
            </button>
          )}
          <nav>
            <h3>照片筛选</h3>
            {(['all', 'pending', 'issues'] as const).map((mode) => {
              const Icon = filterIcons[mode]
              return (
                <button
                  key={mode}
                  aria-pressed={!active && mode === filter}
                  onClick={() => choose(null, mode)}
                >
                  <Icon />
                  {filterNames[mode]}
                  <small className={mode === 'issues' && counts.issues ? 'warn' : ''}>{counts[mode]}</small>
                </button>
              )
            })}
          </nav>
          <div className="directories">
            <h3>
              照片目录
              <button
                className="icon"
                aria-label="添加照片目录"
                title="添加照片目录"
                disabled={!!busy || loading || !!fatal}
                onClick={action('pick')}
              >
                <Plus />
              </button>
            </h3>
            {!hasLibrary && <p>尚未添加目录</p>}
            <div className="tree">
              {index.roots.map((node) => (
                <Branch key={node.id} node={node} active={active?.id ?? null} choose={choose} />
              ))}
            </div>
          </div>
          {!atlas && storage}
        </aside>
        <main>
          <header className="top">
            <div className="flex items-center gap-3 min-w-0">
              <h1 title={active?.path} className="truncate">
                {title}
              </h1>
              <span className="count">{photos.length} 张</span>
            </div>
            <div className="flex flex-1" />
            {hasLibrary && (
              <div className="search">
                <Search />
                <input
                  aria-label="搜索鸟名、文件或目录"
                  placeholder="搜索鸟名、文件或目录"
                  ref={input}
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
                {search ? (
                  <button aria-label="清空搜索" onClick={() => setSearch('')}>
                    <X />
                  </button>
                ) : (
                  <kbd>{navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'} K</kbd>
                )}
              </div>
            )}
            {hasLibrary && (
              <button
                className="plain"
                title={active ? '重新扫描本目录及子目录' : '重新扫描所有目录'}
                onClick={action('refresh')}
                disabled={!!busy}
              >
                <RefreshCw />
                重新扫描
              </button>
            )}
          </header>
          {hasLibrary && (
            <div className="toolbar">
              {active ? (
                <label className="select">
                  <select
                    aria-label="筛选当前目录"
                    value={filter}
                    onChange={(e) => setFilter(e.target.value as Filter)}
                  >
                    <option value="all">全部照片</option>
                    <option value="pending">未处理</option>
                    <option value="issues">文件异常</option>
                  </select>
                  <ChevronDown />
                </label>
              ) : (
                <span>{filter === 'issues' ? '包含缺失、不可读和离线文件' : '所有目录'}</span>
              )}
              {resume && (
                <button className="link" disabled={!!busy} title={resume.stem} onClick={() => open(resume)}>
                  继续浏览
                  <ArrowRight />
                </button>
              )}
              <span className="flex-1" />
              <button
                disabled={!!busy}
                onClick={action('verify')}
                className="plain"
                title="重新扫描并逐个检查文件预览"
              >
                <ShieldCheck />
                检查原文件
              </button>
              <span className="divider" />
              <label className="select">
                <ArrowDownAZ />
                <select aria-label="照片排序" value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
                  <option value="name">名称升序</option>
                  <option value="reverse">名称降序</option>
                  <option value="folder">所在目录</option>
                  <option value="recent">最近导入</option>
                </select>
                <ChevronDown />
              </label>
              <div className="modes">
                <button
                  aria-label="网格视图"
                  title="网格视图"
                  aria-pressed={grid}
                  onClick={() => {
                    setGrid(true)
                    save('layout', 'grid')
                  }}
                >
                  <LayoutGrid />
                </button>
                <button
                  aria-label="列表视图"
                  title="列表视图"
                  aria-pressed={!grid}
                  onClick={() => {
                    setGrid(false)
                    save('layout', 'list')
                  }}
                >
                  <List />
                </button>
              </div>
            </div>
          )}
          {busy && (
            <div className="banner" role="status">
              <LoaderCircle className="spin" />
              {busy}中{progress ? '，已扫描 ' + progress + ' 个文件' : '…'}
            </div>
          )}
          {active && !active.online && (
            <div className="banner warn">
              <AlertTriangle />
              目录离线，记录已保留。接入原盘后请重新扫描。
            </div>
          )}
          {matches.error && (
            <div className="banner warn" role="alert">
              <AlertTriangle />
              鸟种名录查询失败。仍可按已保存的鸟名、文件名或目录搜索。
            </div>
          )}
          {loading || fatal ? (
            <div className="empty">
              {loading ? (
                <LoaderCircle className="spin" />
              ) : (
                <>
                  <h2>无法打开图库</h2>
                  <p>{fatal}</p>
                  <button className="plain" onClick={load}>
                    重试
                  </button>
                </>
              )}
            </div>
          ) : !hasLibrary ? (
            <div className="empty welcome">
              <img src={landscape} alt="" />
              <h2>导入你的第一组照片</h2>
              <p>
                自动读取子目录，同一目录的同名版本只计一张。
                <br />
                原片保留在原来的位置。
              </p>
              <button className="primary" disabled={!!busy} onClick={action('pick')}>
                <FolderPlus />
                选择照片目录
              </button>
              <small>支持 JPEG、PNG、ORF、ARW 等常见 RAW 格式</small>
            </div>
          ) : !photos.length ? (
            <div className="empty">
              <Images />
              <h2>
                {search && matches.loading
                  ? '正在搜索…'
                  : search
                    ? '没有匹配的照片'
                    : filter === 'issues'
                      ? '没有发现异常'
                      : filter === 'pending' && total
                        ? '照片已全部处理'
                        : '目录中暂无照片'}
              </h2>
              {search ? (
                <button className="link" onClick={() => setSearch('')}>
                  清空搜索
                </button>
              ) : filter !== 'all' ? (
                <button className="link" onClick={() => setFilter('all')}>
                  查看全部照片
                </button>
              ) : (
                <p>添加照片后，点击「重新扫描」。</p>
              )}
            </div>
          ) : (
            <Gallery
              key={JSON.stringify([generation, folderId, filter, search, sort, grid])}
              ref={gallery}
              active={!atlas && current < 0}
              grid={grid}
              photos={photos}
            >
              {(p) => {
                const f = index.folders.get(p.folderId)!
                const errors = f.online
                  ? p.files
                      .filter((v) => v.issue)
                      .map((v) => v.name + ' · ' + v.issue)
                      .join('，')
                  : '目录离线'
                return (
                  <button
                    id={'photo-' + p.id}
                    className="photo"
                    key={p.id}
                    title={f.path + '\n' + p.files.map((v) => v.name).join('  ')}
                    disabled={!!busy}
                    onClick={() => open(p)}
                  >
                    <div className="photo-box">
                      <Thumbnail photo={p} online={f.online} small={!grid} />
                      {p.files.length > 1 && (
                        <span className="stack">
                          <Layers />
                          {p.files.length}
                        </span>
                      )}
                    </div>
                    <div className="label">
                      <b className="truncate">{p.stem}</b>
                      {p.birds.length > 0 && (
                        <span className="bird-label truncate" title={p.birds.map((b) => b.zh).join('、')}>
                          {p.birds.map((b) => b.zh).join('、')}
                        </span>
                      )}
                      {grid && p.status === 'empty' && <span className="empty-label">已确认留空</span>}
                      <span title={f.path} className="truncate">
                        {f.name}
                      </span>
                      {errors && (
                        <small className="warn truncate" title={errors}>
                          <AlertTriangle />
                          {errors}
                        </small>
                      )}
                    </div>
                    <span className="formats">{p.files.map((v) => v.format).join(' · ')}</span>
                    <span className="status">{statusNames[p.status]}</span>
                  </button>
                )
              }}
            </Gallery>
          )}
          {hasLibrary && (
            <footer>
              <span className="truncate" title={active?.path}>
                <HardDrive />
                {active?.path ?? index.roots.length + ' 个根目录 · ' + index.files + ' 个文件'}
              </span>
              <span className="flex-1" />
              <span>
                已处理 {done} / {total} 张
              </span>
              <progress max={total || 1} value={done} />
              <span>剩余 {total - done} 张</span>
            </footer>
          )}
        </main>
      </div>
      {current >= 0 && (
        <Viewer
          fromAtlas={atlas}
          photos={session}
          history={data.history}
          commit={commit}
          savedNote={savedNote}
          current={current}
          folders={index.folders}
          select={open}
          close={close}
          notify={notify}
        />
      )}
      {message && (
        <button onClick={() => setMessage('')} className="toast" role="status">
          {warning ? <AlertTriangle className="warn" /> : <CheckCircle2 />}
          {message}
          <X />
        </button>
      )}
      {info && (
        <Settings
          initial={info}
          data={data}
          close={() => setInfo(undefined)}
          savedNote={savedNote}
          refreshed={refreshed}
          review={(id) => {
            const records = data.photos.filter((p) => p.birds.some((b) => b.id === id))
            setInfo(undefined)
            if (records.length) open(records[0], records)
          }}
        />
      )}
    </>
  )
}

createRoot(document.getElementById('root')!).render(<App />)
