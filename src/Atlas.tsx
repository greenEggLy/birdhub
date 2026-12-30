import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import {
  ArrowLeft,
  ArrowRight,
  Bird,
  BookOpen,
  Check,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  Database,
  FolderOpen,
  Image as ImageIcon,
  Images,
  LoaderCircle,
  Network,
  Search,
  Star,
  X,
} from 'lucide-react'
import { applyEdit, type Changes, type Node, type Photo, type Snapshot } from './library'
import { isComposing } from './annotationLogic'
import { useBirdSearch } from './useBirdSearch'
import { Thumbnail } from './Preview'
import {
  albumsFor,
  countsFor,
  coverOf,
  label,
  makeTree,
  rankLabels,
  speciesList,
  type Branch,
  type Classification,
  type Entry,
} from './atlasLogic'
import landscape from './landscape.svg'

type Props = {
  data: Snapshot
  folders: Map<number, Node>
  navigation: ReactNode
  storage: ReactNode
  active: boolean
  open: (photo: Photo, list: Photo[]) => void
  manage: () => void
  loading: boolean
  fatal: string
  reload: () => void
  notify: (message: string, problem?: boolean) => void
  commit: (changes: Changes) => void
}

let catalogue: Promise<Classification> | undefined
export function resetCatalogue() {
  catalogue = undefined
}
const emptyTaxa: Classification['taxa'] = []

type TreeProps = {
  branches: Branch[]
  full: boolean
  counts: Map<number, number>
  expanded: Set<number>
  current?: Branch
  toggle: (seq: number) => void
  visit: (node: Branch) => void
}
function Branches(props: TreeProps) {
  const { branches, counts, expanded, current, toggle, visit, full } = props
  return (
    <ul className="taxa">
      {branches.map((node) => {
        const n = counts.get(node.seq) ?? 0
        if (!node.total || (!full && !n)) return null
        const show = expanded.has(node.seq)
        const name = label(node)
        const title = [node.zh, node.scientific, node.english].filter(Boolean).join(' · ')
        return (
          <li key={node.seq}>
            <div className={'taxon' + (node === current ? ' chosen' : '')} id={'taxon-' + node.seq}>
              {!node.id && (
                <button
                  className="toggle"
                  aria-label={(show ? '折叠' : '展开') + name}
                  aria-expanded={show}
                  onClick={() => toggle(node.seq)}
                >
                  {show ? <ChevronDown /> : <ChevronRight />}
                </button>
              )}
              <button
                className={'taxon-name' + (n ? '' : ' absent')}
                title={title}
                aria-current={node === current ? 'true' : undefined}
                onClick={() => visit(node)}
              >
                {node.id && (n ? <Check /> : <span className="leaf-dot" />)}
                <span className="truncate">{name}</span>
                {!node.zh && <small>{rankLabels[node.rank]}</small>}
                {!node.id && (
                  <small className="taxon-count">
                    {n}/{node.total}
                  </small>
                )}
              </button>
            </div>
            {!node.id && show && <Branches {...props} branches={node.children} />}
          </li>
        )
      })}
    </ul>
  )
}

function Trail({ node, visit }: { node: Branch; visit: (b?: Branch) => void }) {
  return (
    <div className="lineage">
      <button onClick={() => visit()}>全部鸟种</button>
      {node.ancestors.map((parent) => (
        <span key={parent.seq}>
          <ChevronRight />
          <button className="truncate" title={parent.scientific} onClick={() => visit(parent)}>
            {label(parent)}
            {!parent.zh && ' ' + rankLabels[parent.rank]}
          </button>
        </span>
      ))}
    </div>
  )
}

function SpeciesTile({
  node,
  entries,
  online,
  full,
  onClick,
}: {
  node: Branch
  entries: Entry[]
  online: (photo: Photo) => boolean
  full: boolean
  onClick: () => void
}) {
  const cover = coverOf(entries, (photo) => online(photo) && photo.files.some((v) => !v.issue))
  const family = node.ancestors[1]
  return (
    <button
      className={'species-tile' + (cover ? '' : ' missing')}
      onClick={onClick}
      aria-label={label(node) + '，' + (cover ? entries.length + ' 张照片' : '未收录')}
      title={[label(node), node.english, node.scientific].join(' · ')}
      id={'species-' + node.seq}
    >
      <span className="species-cover">
        {cover ? (
          <Thumbnail key={cover.photo.id} photo={cover.photo} online={online(cover.photo)} backdrop={!full} />
        ) : (
          <Bird />
        )}
        {!full && (
          <span className="stack">
            <Images />
            {entries.length} 张
          </span>
        )}
      </span>
      <span className="species-text">
        <b className="truncate">{label(node)}</b>
        {node.zh && <span className="truncate">{node.english}</span>}
        <i className="truncate">{node.scientific}</i>
      </span>
      {full && (
        <>
          <span className="classification truncate">
            {label(node.ancestors[0])}
            <br />
            {label(family)}
          </span>
          <span className="collected-status">{cover ? entries.length + ' 张' : '未收录'}</span>
          <ChevronRight />
        </>
      )}
    </button>
  )
}

function Album({
  node,
  entries,
  online,
  open,
  notify,
  commit,
  manage,
}: {
  node: Branch
  entries: Entry[]
  online: (p: Photo) => boolean
} & Pick<Props, 'open' | 'notify' | 'commit' | 'manage'>) {
  const [onlyStars, setOnlyStars] = useState(false)
  const [busy, setBusy] = useState(false)
  const [limit, setLimit] = useState(80)
  const stars = entries.filter(({ tag }) => tag.featured)
  const starred = onlyStars && stars.length > 0
  const shown = starred ? stars : entries
  const primary = coverOf(entries, (p) => online(p) && p.files.some((v) => !v.issue))
  useEffect(() => {
    if (!stars.length) setOnlyStars(false)
  }, [stars.length])
  async function change(kind: 'cover' | 'feature', { photo, tag }: Entry) {
    if (busy) return
    const value = kind === 'cover' ? !tag.cover : !tag.featured
    setBusy(true)
    try {
      const changes = await applyEdit({ kind, value, id: photo.id, speciesId: tag.id })
      commit(changes)
      if (kind === 'cover') notify(value ? '已设为' + label(node) + '的封面' : '已恢复自动选择封面', false)
    } catch (e) {
      notify('保存失败，' + String(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <>
      <div className="species-heading">
        <div>
          <h2>
            {label(node)}
            {!entries.length && <small>未收录</small>}
          </h2>
          <p>
            {node.zh && node.english} <i>{node.scientific}</i>
          </p>
        </div>
        <span className="taxon-meta">
          {node.china && <small>中国有记录</small>}
          {node.extinction && <small>{node.extinction}</small>}
        </span>
      </div>
      {!entries.length ? (
        <div className="atlas-empty">
          <Bird />
          <h2>还没有收录{label(node)}</h2>
          <p>在照片管理中给照片添加这个鸟种，照片就会出现在这里。</p>
          <button className="plain" onClick={manage}>
            去照片管理 <ArrowRight />
          </button>
        </div>
      ) : (
        <>
          <div className="album-tabs">
            <button aria-pressed={!starred} onClick={() => setOnlyStars(false)}>
              全部照片 {entries.length}
            </button>
            <button aria-pressed={starred} disabled={!stars.length} onClick={() => setOnlyStars(true)}>
              <Star />
              精选 {stars.length}
            </button>
            <small>精选优先</small>
          </div>
          <div className="album-grid">
            {shown.slice(0, limit).map((entry) => {
              const { photo, tag } = entry
              const coverLabel = tag.cover ? '恢复自动封面' : '设为封面'
              const featureLabel = tag.featured ? '取消精选' : '加入精选'
              return (
                <article key={photo.id}>
                  <button
                    id={'atlas-photo-' + photo.id}
                    className="album-image"
                    aria-label={'查看 ' + photo.stem}
                    onClick={() =>
                      open(
                        photo,
                        shown.map((e) => e.photo),
                      )
                    }
                  >
                    <Thumbnail photo={photo} online={online(photo)} />
                    {primary === entry && <span className="stack">{tag.cover ? '封面' : '自动封面'}</span>}
                  </button>
                  <div className="album-caption">
                    <span className="truncate" title={photo.stem}>
                      {photo.stem}
                    </span>
                    <button
                      aria-label={featureLabel + ' ' + photo.stem}
                      className="icon star"
                      title={featureLabel}
                      disabled={busy}
                      aria-pressed={tag.featured}
                      onClick={() => void change('feature', entry)}
                    >
                      <Star />
                    </button>
                    <button
                      aria-label={coverLabel + ' ' + photo.stem}
                      className="icon"
                      title={coverLabel}
                      disabled={busy}
                      aria-pressed={tag.cover}
                      onClick={() => void change('cover', entry)}
                    >
                      <ImageIcon />
                    </button>
                  </div>
                  {photo.note && (
                    <p className="album-note truncate" title={photo.note}>
                      {photo.note}
                    </p>
                  )}
                </article>
              )
            })}
          </div>
          {limit < shown.length && (
            <button className="more plain" onClick={() => setLimit(limit + 80)}>
              显示更多照片
            </button>
          )}
        </>
      )}
    </>
  )
}

export function Atlas(props: Props) {
  const { data, folders, navigation, storage, active, manage, loading, fatal, reload } = props
  const [catalog, setCatalog] = useState<Classification>()
  const [problem, setProblem] = useState('')
  const [retry, setRetry] = useState(0)
  const [full, setFull] = useState(false)
  const [china, setChina] = useState(false)
  const [byName, setByName] = useState(false)
  const [query, setQuery] = useState('')
  const [branch, setBranch] = useState<number>()
  const [species, setSpecies] = useState<number>()
  const [expanded, setExpanded] = useState(new Set<number>())
  const [limit, setLimit] = useState(80)
  const input = useRef<HTMLInputElement>(null)
  const scroll = useRef<HTMLDivElement>(null)
  const lastPosition = useRef(0)
  useEffect(() => {
    let stale = false
    catalogue ??= invoke<Classification>('classification')
    catalogue
      .then((result) => {
        if (!stale) setCatalog(result)
      })
      .catch((e) => {
        catalogue = undefined
        if (!stale) setProblem(String(e))
      })
    return () => {
      stale = true
    }
  }, [retry])

  const albums = useMemo(() => albumsFor(data.photos), [data.photos])
  const hasChina = useMemo(() => catalog?.taxa.some((t) => t.china), [catalog])
  const restricted = full && china && !!hasChina
  const tree = useMemo(() => makeTree(catalog?.taxa ?? emptyTaxa, restricted), [catalog, restricted])
  const { counts, total } = useMemo(() => countsFor(tree, albums), [tree, albums])
  function visible(seq?: number) {
    const item = seq === undefined ? undefined : tree.nodes.get(seq)
    return item && item.total && (full || counts.has(item.seq)) ? item : undefined
  }
  const scope = visible(branch)
  const detail = visible(species)
  const searching = !!query.trim()
  const current = detail ?? (!searching ? scope : undefined)
  const result = useBirdSearch(query, full ? 'full' : 'collected', data.history)
  const list = useMemo(
    () => speciesList(tree, albums, full, scope, searching ? result.hits : undefined, byName),
    [tree, albums, full, scope, searching, result.hits, byName],
  )
  const online = (photo: Photo) => !!folders.get(photo.folderId)?.online
  const ready = !loading && !!catalog && !fatal
  useEffect(() => {
    if (!ready) return
    if (!detail) setSpecies(undefined)
    if (!scope) setBranch(undefined)
  }, [detail, scope, ready])

  function toggle(seq: number) {
    setExpanded((prev) => {
      const next = new Set(prev)
      if (!next.delete(seq)) next.add(seq)
      return next
    })
  }
  function visit(node?: Branch) {
    if (node?.id) {
      if (!detail) lastPosition.current = scroll.current?.scrollTop ?? 0
      setSpecies(node.seq)
    } else {
      setQuery('')
      setSpecies(undefined)
      setBranch(node?.seq)
      setLimit(80)
    }
    if (node) {
      setExpanded((prev) => new Set([...prev, ...node.ancestors.map((b) => b.seq), node.seq]))
    }
    if (scroll.current) scroll.current.scrollTop = 0
    input.current?.blur()
  }
  function back() {
    if (!detail) return
    setSpecies(undefined)
    requestAnimationFrame(() => {
      if (scroll.current) scroll.current.scrollTop = lastPosition.current
      const el = document.getElementById('species-' + detail.seq)
      el?.focus({ preventScroll: true })
      el?.scrollIntoView({ block: 'nearest' })
    })
  }
  function search(value: string) {
    setQuery(value)
    setSpecies(undefined)
    setLimit(80)
    if (scroll.current) scroll.current.scrollTop = 0
  }
  useEffect(() => {
    if (current && active)
      document.getElementById('taxon-' + current.seq)?.scrollIntoView({ block: 'nearest' })
  }, [current, active, full])
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = 0
    setLimit(80)
  }, [full, restricted, byName])
  useEffect(() => {
    if (!active) return
    function key(e: KeyboardEvent) {
      if (isComposing(e) || e.defaultPrevented) return
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        input.current?.focus()
        input.current?.select()
      } else if (e.key === 'Escape') {
        if (detail) back()
        else if (query) search('')
        else if (scope) visit()
        input.current?.blur()
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })
  const number = (n: number) => n.toLocaleString('zh-CN')
  return (
    <>
      <aside className="sidebar">
        {navigation}
        <div className="taxonomy">
          <div className="tree-title">
            <h3>分类树</h3>
            <button
              className="icon"
              title="折叠全部"
              aria-label="折叠全部"
              onClick={() => setExpanded(new Set())}
            >
              <ChevronsDownUp />
            </button>
          </div>
          <button className="all-species" aria-pressed={!current && !searching} onClick={() => visit()}>
            <Network />
            全部鸟种 <small>{full ? number(total) + '/' + number(tree.species.size) : number(total)}</small>
          </button>
          <div className="atlas-tree">
            {ready && (
              <Branches
                branches={tree.roots}
                counts={counts}
                expanded={expanded}
                current={current}
                full={full}
                toggle={toggle}
                visit={visit}
              />
            )}
            {ready && !full && !total && <p>标注后会在这里显示已收录的分类。</p>}
          </div>
          {catalog && (
            <div className="release">
              <Database />
              {catalog.release}
            </div>
          )}
        </div>
        {storage}
      </aside>
      <main>
        <header className="top">
          <h1>我的图鉴</h1>
          <div className="atlas-mode" aria-label="图鉴范围">
            <button aria-pressed={!full} onClick={() => setFull(false)}>
              <BookOpen />
              已收录
            </button>
            <button aria-pressed={full} onClick={() => setFull(true)}>
              <Network />
              完整分类树
            </button>
          </div>
          <div className="flex-1" />
          <div className="search">
            <Search />
            <input
              ref={input}
              aria-label="搜索鸟种"
              placeholder="搜索鸟名或学名"
              value={detail ? '' : query}
              onChange={(e) => search(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !isComposing(e.nativeEvent) && searching && !detail && list[0])
                  visit(list[0])
              }}
            />
            {!detail && query ? (
              <button aria-label="清空搜索" onClick={() => search('')}>
                <X />
              </button>
            ) : (
              <kbd>{navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'} K</kbd>
            )}
          </div>
        </header>
        <div className="atlas-summary">
          <span>
            已收录 <b>{number(total)}</b> 种
          </span>
          {full && <span>共 {number(tree.species.size)} 种</span>}
          <span className="divider" />
          <span>
            图库 <b>{number(data.photos.length)}</b> 张照片
          </span>
          <div className="flex-1" />
          {full && hasChina && (
            <label title="仅显示所采用地区名录中有中国记录的物种">
              <input type="checkbox" checked={china} onChange={(e) => setChina(e.target.checked)} />
              仅中国有记录
            </label>
          )}
          {!detail && !searching && (
            <label className="select">
              <select
                aria-label="鸟种排序"
                value={byName ? 'name' : 'taxonomy'}
                onChange={(e) => setByName(e.target.value === 'name')}
              >
                <option value="taxonomy">分类顺序</option>
                <option value="name">名称顺序</option>
              </select>
              <ChevronDown />
            </label>
          )}
        </div>
        {fatal || problem ? (
          <div className="atlas-empty">
            <h2>{fatal ? '无法打开图库' : '无法读取鸟种名录'}</h2>
            <p>{fatal || problem}</p>
            <button
              className="plain"
              onClick={() => {
                if (fatal) reload()
                else {
                  setProblem('')
                  setRetry(retry + 1)
                }
              }}
            >
              重试
            </button>
          </div>
        ) : !ready ? (
          <div className="atlas-empty">
            <LoaderCircle className="spin" />
          </div>
        ) : (
          <div
            className="atlas-body"
            ref={scroll}
            onScroll={(e) => {
              const el = e.currentTarget
              if (!detail && el.scrollHeight - el.scrollTop - el.clientHeight < 600 && limit < list.length)
                setLimit(limit + 80)
            }}
          >
            {detail ? (
              <>
                <div className="album-toolbar">
                  <button className="link" onClick={back}>
                    <ArrowLeft />
                    {searching ? '返回搜索结果' : '返回列表'}
                  </button>
                  <Trail node={detail} visit={visit} />
                </div>
                <Album
                  key={detail.seq}
                  node={detail}
                  entries={albums.get(detail.id!) ?? []}
                  online={online}
                  open={props.open}
                  notify={props.notify}
                  commit={props.commit}
                  manage={manage}
                />
              </>
            ) : (
              <>
                {searching ? (
                  <div className="search-count">
                    <span>
                      {result.loading
                        ? '正在搜索…'
                        : result.error || '找到 ' + number(list.length) + ' 个鸟种'}
                    </span>
                    <button className="link" onClick={() => search('')}>
                      清空搜索
                    </button>
                  </div>
                ) : scope ? (
                  <div className="scope-heading">
                    <Trail node={scope} visit={visit} />
                    <h2>
                      {label(scope)}
                      {!scope.zh && ' ' + rankLabels[scope.rank]}
                      <small>
                        {scope.zh && scope.scientific}　收录 {counts.get(scope.seq) ?? 0} / {scope.total} 种
                      </small>
                    </h2>
                  </div>
                ) : null}
                {!list.length && !searching && !full ? (
                  <div className="atlas-empty first-species">
                    <img src={landscape} alt="" />
                    <h2>收录你的第一种鸟</h2>
                    <p>
                      {data.photos.length
                        ? '给一张照片标注鸟名，它就会出现在你的图鉴里。'
                        : '导入照片，标注鸟名，开始记录自己拍过的鸟。'}
                    </p>
                    <button className="primary" onClick={manage}>
                      <FolderOpen />
                      {data.photos.length ? '去标注照片' : '去照片管理'}
                    </button>
                    <button className="link" onClick={() => setFull(true)}>
                      先浏览完整分类树 <ArrowRight />
                    </button>
                  </div>
                ) : !list.length && !result.loading && !result.error ? (
                  <div className="atlas-empty">
                    <Search />
                    <h2>{full ? '没有匹配的鸟种' : '已收录中没有匹配的鸟种'}</h2>
                    {!full ? (
                      <button className="plain" onClick={() => setFull(true)}>
                        在完整分类树中搜索
                      </button>
                    ) : restricted ? (
                      <button className="plain" onClick={() => setChina(false)}>
                        搜索全球鸟种
                      </button>
                    ) : (
                      <button className="plain" onClick={() => search('')}>
                        返回鸟种列表
                      </button>
                    )}
                  </div>
                ) : (
                  <div className={full ? 'species-list' : 'species-grid'}>
                    {list.slice(0, limit).map((node) => (
                      <SpeciesTile
                        key={node.seq}
                        node={node}
                        full={full}
                        online={online}
                        entries={albums.get(node.id!) ?? []}
                        onClick={() => visit(node)}
                      />
                    ))}
                  </div>
                )}
                {limit < list.length && (
                  <button className="more plain" onClick={() => setLimit(limit + 80)}>
                    显示更多鸟种
                  </button>
                )}
              </>
            )}
          </div>
        )}
      </main>
    </>
  )
}
