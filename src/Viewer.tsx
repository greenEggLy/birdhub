import { useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  ArrowLeft,
  Check,
  CheckSquare,
  Undo2,
  Bird,
  Files,
  ChevronLeft,
  ChevronRight,
  FolderSearch,
  ImageOff,
  LoaderCircle,
  Maximize2,
  Minimize2,
  PanelRight,
} from 'lucide-react'
import {
  applyEdit,
  type Edit,
  type History,
  type Changes,
  humanSize,
  reveal,
  statusNames,
  type Node,
  type Photo,
} from './library'
import { Thumbnail, usePreview } from './Preview'
import { ImageStage } from './ImageStage'

import { Annotations, type SaveNote } from './Annotations'
import { isComposing, selectPhotos } from './annotationLogic'

type ViewerProps = {
  fromAtlas: boolean
  photos: Photo[]
  current: number
  folders: Map<number, Node>
  select: (photo: Photo) => void
  close: () => void
  notify: (message: string, problem?: boolean) => void
  history: History
  savedNote: SaveNote
  commit: (changes: Changes) => void
}
function Prefetch({ photo }: { photo: Photo }) {
  usePreview(photo.files, 'annotate', true, undefined, 3)
  return null
}

export function Viewer({
  fromAtlas,
  photos,
  current,
  folders,
  select,
  close,
  notify,
  history,
  savedNote,
  commit,
}: ViewerProps) {
  const [mode, setMode] = useState<'marks' | 'files' | 'hidden'>('marks')
  const [multi, setMulti] = useState(false)
  const [busy, setBusy] = useState(false)
  const [fullscreen, setFullscreen] = useState(false)
  const entered = useRef(false)
  const transitioning = useRef(false)
  async function toggleFullscreen() {
    if (transitioning.current) return
    transitioning.current = true
    try {
      const win = getCurrentWindow()
      if (fullscreen) {
        if (entered.current) await win.setFullscreen(false)
        entered.current = false
      } else if (!(await win.isFullscreen())) {
        await win.setFullscreen(true)
        entered.current = true
      }
      setFullscreen(!fullscreen)
    } catch (e) {
      setFullscreen(false)
      notify('切换全屏失败，' + String(e))
    } finally {
      transitioning.current = false
    }
  }
  useEffect(() => {
    if (!fullscreen) return
    const sync = async () => {
      if (entered.current && !transitioning.current && !(await getCurrentWindow().isFullscreen())) {
        entered.current = false
        setFullscreen(false)
      }
    }
    window.addEventListener('resize', sync)
    return () => window.removeEventListener('resize', sync)
  }, [fullscreen])
  const saving = useRef(false)
  const input = useRef<HTMLInputElement>(null)
  const active = useRef<HTMLButtonElement>(null)
  const photo = photos[current]
  const folder = folders.get(photo.folderId)!
  const [group, setGroup] = useState({ anchor: photo.id, ids: [photo.id] })
  const selectedIds = new Set(group.ids)
  const selection = photos.filter((p) => selectedIds.has(p.id))
  const multiple = selection.length > 1
  const previous = photos[current - 1]
  function clearSelection() {
    setGroup({ anchor: photo.id, ids: [photo.id] })
    setMulti(false)
  }
  function go(index: number, toggle = false, range = false) {
    if (!photos[index]) return
    const next = selectPhotos(
      photos.map((p) => p.id),
      group.ids,
      group.anchor,
      index,
      toggle,
      range,
    )
    setGroup(next)
    if (next.ids.length > 1) setMode('marks')
    select(photos.find((p) => p.id === next.focus)!)
  }
  async function edit(action: Edit) {
    if (saving.current) return false
    saving.current = true
    setBusy(true)
    try {
      const changes = await applyEdit(action)
      commit(changes)
      const count = changes.marks.length
      if (!count) notify('所选照片已包含这些鸟种', false)
      else if (action.kind === 'undo') notify('已撤销添加，恢复了 ' + count + ' 张照片', false)
      else if (action.kind === 'add' && action.ids.length > 1)
        notify('已为 ' + count + ' 张照片追加鸟种', false)
      return true
    } catch (e) {
      notify('标注未保存，' + String(e))
      return false
    } finally {
      saving.current = false
      setBusy(false)
    }
  }
  useEffect(() => {
    active.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [current])
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (
        e.defaultPrevented ||
        isComposing(e) ||
        (e.target instanceof HTMLElement && e.target.closest('input,textarea,select,[contenteditable]'))
      )
        return
      const mod = e.ctrlKey || e.metaKey
      if (e.key === 'F11' || (fullscreen && e.key === 'Escape')) {
        if (!e.repeat) void toggleFullscreen()
      } else if (fullscreen) {
        if (e.key === 'ArrowLeft') go(current - 1)
        else if (e.key === 'ArrowRight') go(current + 1)
        else return
      } else if (mod && e.key.toLowerCase() === 'z' && history.undoCount && !e.shiftKey)
        void edit({ kind: 'undo' })
      else if (mod && e.key.toLowerCase() === 'a') {
        setGroup({ anchor: photo.id, ids: photos.map((p) => p.id) })
        setMode('marks')
      } else if (mod || e.altKey) return
      else if (e.key === 'Escape') {
        if (multi || multiple) clearSelection()
        else close()
      } else if (e.key === 'ArrowLeft') go(current - 1, false, e.shiftKey)
      else if (e.key === 'ArrowRight') go(current + 1, false, e.shiftKey)
      else if (e.key === 'Tab' && !e.shiftKey && !multiple && previous?.birds.length)
        void edit({ kind: 'copy', id: photo.id, previous: previous.id })
      else if (e.key === ' ') {
        if (!e.repeat && !multiple && !photo.birds.length)
          void edit({ kind: 'empty', id: photo.id, value: photo.status !== 'empty' })
      } else if (e.key === 'i' || e.key === 'I') setMode(mode === 'files' ? 'marks' : 'files')
      else if (e.key === '/' || /^[a-zA-Z\u3400-\u9fff]$/.test(e.key)) {
        const char = e.key
        function startSearch() {
          const field = input.current
          if (!field) return
          field.focus()
          if (char !== '/')
            field.setRangeText(char, field.selectionStart ?? 0, field.selectionEnd ?? 0, 'end')
          field.dispatchEvent(new Event('input', { bubbles: true }))
        }
        if (mode === 'marks') startSearch()
        else {
          setMode('marks')
          requestAnimationFrame(startSearch)
        }
      } else return
      e.preventDefault()
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  })
  const first = Math.max(0, current - 40)
  return (
    <section className={'viewer' + (fullscreen ? ' fullscreen' : '')} aria-label="大图浏览">
      <header className="viewer-header">
        <button className="plain" onClick={close} title={fromAtlas ? '返回图鉴 (Esc)' : '返回图库 (Esc)'}>
          <ArrowLeft />
          {fromAtlas ? '返回图鉴' : '返回图库'}
        </button>
        <span className="divider" />
        <div className="min-w-0 flex-1">
          <h2 className="truncate">{photo.stem}</h2>
          <p className="truncate" title={folder.path}>
            {folder.path}
          </p>
        </div>
        <div className="arrows">
          <button title="上一张 (←)" disabled={!current} onClick={() => go(current - 1)}>
            <ChevronLeft />
          </button>
          <span>
            {current + 1} / {photos.length}
          </span>
          <button title="下一张 (→)" disabled={current + 1 === photos.length} onClick={() => go(current + 1)}>
            <ChevronRight />
          </button>
        </div>
        <button
          className="plain multi"
          aria-pressed={multi || multiple}
          title="多选照片，或按住 Shift 连选、Ctrl / ⌘ 间选"
          onClick={() => {
            if (multi || multiple) clearSelection()
            else {
              setMode('marks')
              setMulti(true)
            }
          }}
        >
          <CheckSquare />
          {multi || multiple ? '已选 ' + selection.length + ' 张' : '多选'}
        </button>
        <button
          className="plain undo"
          disabled={!history.undoCount || busy}
          title="撤销最近一次添加 (⌘/Ctrl + Z)"
          onClick={() => void edit({ kind: 'undo' })}
        >
          <Undo2 />
          撤销{history.undoCount > 1 ? ' ' + history.undoCount + ' 张' : ''}
        </button>
        <button className="icon" title="全屏看图 (F11)" onClick={() => void toggleFullscreen()}>
          <Maximize2 />
        </button>
        <button
          className="icon"
          title="显示或隐藏侧栏"
          aria-pressed={mode !== 'hidden'}
          onClick={() => setMode(mode === 'hidden' ? 'marks' : 'hidden')}
        >
          <PanelRight />
        </button>
      </header>
      {fullscreen && (
        <div className="fs-controls">
          <button title="上一张 (←)" disabled={!current} onClick={() => go(current - 1)}>
            <ChevronLeft />
          </button>
          <span>
            {current + 1} / {photos.length}
          </span>
          <button title="下一张 (→)" disabled={current + 1 === photos.length} onClick={() => go(current + 1)}>
            <ChevronRight />
          </button>
          <button title="退出全屏 (Esc)" onClick={() => void toggleFullscreen()}>
            <Minimize2 />
          </button>
        </div>
      )}
      <Lightbox
        key={photo.id}
        photo={photo}
        folder={folder}
        mode={fullscreen ? 'hidden' : mode}
        notify={notify}
        panel={
          <>
            <div className="panel-tabs">
              <button aria-pressed={mode === 'marks'} onClick={() => setMode('marks')}>
                <Bird />
                标注
              </button>
              <button aria-pressed={mode === 'files'} title="文件信息 (I)" onClick={() => setMode('files')}>
                <Files />
                文件 {photo.files.length}
              </button>
            </div>
            {mode === 'marks' && (
              <Annotations
                input={input}
                photo={photo}
                previous={previous}
                selection={selection}
                history={history}
                savedNote={savedNote}
                busy={busy}
                edit={edit}
                clearSelection={clearSelection}
              />
            )}
          </>
        }
      />
      <div
        className="film"
        onWheel={(e) => {
          if (!e.deltaX) e.currentTarget.scrollLeft += e.deltaY
        }}
      >
        {photos.slice(first, current + 41).map((p, i) => (
          <button
            key={p.id}
            ref={p.id === photo.id ? active : null}
            aria-current={p.id === photo.id ? 'true' : undefined}
            aria-pressed={selectedIds.has(p.id)}
            title={p.stem + ' · ' + (p.birds.map((b) => b.zh).join('、') || statusNames[p.status])}
            onClick={(e) => go(first + i, e.metaKey || e.ctrlKey || (multi && !e.shiftKey), e.shiftKey)}
          >
            <Thumbnail small photo={p} online={folders.get(p.folderId)!.online} />
            {(multi || multiple) && selectedIds.has(p.id) && (
              <span className="checked">
                <Check />
              </span>
            )}
            {p.status !== 'pending' && <span className={'film-dot ' + p.status} />}
          </button>
        ))}
      </div>
      <div className="viewer-foot">
        <span>
          {folder.name}　已处理 {folder.done} / {folder.total}
        </span>
        <progress max={folder.total || 1} value={folder.done} />
        <span className="flex-1" />
        {multi || multiple
          ? '点击增减选择　Shift 连选　Esc 取消'
          : '← → 切图　/ 搜索　Tab 沿用　空格 留空　Shift 连选'}
      </div>
      {[photos[current + 1], photos[current - 1]].map(
        (p) => p && folders.get(p.folderId)!.online && <Prefetch key={p.id} photo={p} />,
      )}
    </section>
  )
}

function Lightbox({
  photo,
  folder,
  mode,
  panel,
  notify,
}: {
  photo: Photo
  folder: Node
  mode: string
  panel: React.ReactNode
  notify: (s: string) => void
}) {
  const [version, setVersion] = useState<number>()
  const fit = usePreview(photo.files, 'annotate', folder.online, version, 0)
  const selected = version ?? fit?.image?.version.id ?? photo.files[0].id
  const file = photo.files.find((f) => f.id === selected)!
  const error = !folder.online
    ? '目录离线，请接入原盘后重新扫描'
    : fit?.error
      ? '无法读取照片，请检查原文件'
      : null

  return (
    <div className="flex min-h-0 min-w-0">
      {fit?.image && !error ? (
        <ImageStage key={fit.image.version.id} preview={fit.image} files={photo.files} />
      ) : (
        <div className="stage">
          <div className="canvas">
            {error ? (
              <div className="unavailable">
                <ImageOff />
                {error}
              </div>
            ) : (
              <LoaderCircle className="spin" />
            )}
          </div>
        </div>
      )}
      {mode !== 'hidden' && (
        <aside className="details" key={mode}>
          {panel}
          {mode === 'files' && (
            <div className="file-panel">
              <h3>
                文件版本 <small>{photo.files.length}</small>
              </h3>
              <div className="versions">
                {photo.files.map((f) => (
                  <button
                    key={f.id}
                    aria-pressed={f.id === selected}
                    disabled={!folder.online || f.issue === '文件缺失'}
                    onClick={() => {
                      setVersion(f.id)
                    }}
                  >
                    <span className="format">{f.format}</span>
                    <span className="min-w-0 flex-1">
                      <b className="truncate block" title={f.name}>
                        {f.name}
                      </b>
                      <small>{!folder.online ? '目录离线' : f.issue || humanSize(f.bytes)}</small>
                    </span>
                    {f.id === selected && <Check size={15} />}
                  </button>
                ))}
              </div>
              <button
                className="plain locate"
                disabled={!folder.online || file.issue === '文件缺失'}
                onClick={() => void reveal(selected).catch((e) => notify(String(e)))}
              >
                <FolderSearch />
                定位原文件
              </button>
              <div className="info-list">
                <div>所在目录</div>
                <p>{folder.path}</p>
                <div>处理状态</div>
                <p>{statusNames[photo.status]}</p>
                <div>目录进度</div>
                <p>
                  已处理 {folder.done} / {folder.total} 张
                </p>
              </div>
            </div>
          )}
        </aside>
      )}
    </div>
  )
}
