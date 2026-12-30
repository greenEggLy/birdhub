import { useEffect, useRef, useState, type RefObject } from 'react'
import { Bird as BirdIcon, Check, CircleDashed, Copy, NotebookPen, Plus, Search, X } from 'lucide-react'
import { statusNames, type Bird, type Photo, type Edit, type History } from './library'
import { useBirdSearch } from './useBirdSearch'
import { isComposing } from './annotationLogic'
import { draftText, flushNote, scheduleNote } from './notes'

export type SaveNote = (id: number, note: string) => void
type Props = {
  photo: Photo
  previous?: Photo
  selection: Photo[]
  history: History
  input: RefObject<HTMLInputElement | null>
  busy: boolean
  edit: (e: Edit) => Promise<boolean>
  savedNote: SaveNote
  clearSelection: () => void
}

function NoteEditor({
  photo,
  savedNote,
  multiple,
}: {
  photo: Photo
  savedNote: SaveNote
  multiple: boolean
}) {
  const [note, setNote] = useState(() => draftText(photo))
  const [state, setState] = useState<'saving' | 'saved' | 'failed' | 'idle'>('idle')
  useEffect(() => {
    const restored = draftText(photo)
    if (restored !== photo.note) scheduleNote(photo, restored, setState, savedNote)
    return () => {
      void flushNote(photo.id)
    }
  }, [photo.id])
  return (
    <section className="note-editor">
      <div className="section-caption">
        <label htmlFor="photo-note">
          <NotebookPen /> {multiple ? '当前照片备注' : '照片备注'}
        </label>
        {state === 'failed' ? (
          <button className="warn" onClick={() => void flushNote(photo.id)}>
            保存失败，重试
          </button>
        ) : (
          <small role="status">{state === 'saving' ? '保存中…' : state === 'saved' ? '已保存' : ''}</small>
        )}
      </div>
      <textarea
        value={note}
        id="photo-note"
        rows={3}
        placeholder="记下拍摄时的见闻…"
        onKeyDown={(e) => {
          if (e.key === 'Escape' && !isComposing(e.nativeEvent)) {
            e.stopPropagation()
            e.currentTarget.blur()
          }
        }}
        onChange={(e) => {
          setNote(e.target.value)
          scheduleNote(photo, e.target.value, setState, savedNote)
        }}
        onBlur={() => void flushNote(photo.id)}
      />
    </section>
  )
}

export function Annotations({
  photo,
  previous,
  selection,
  history,
  input,
  busy,
  edit,
  savedNote,
  clearSelection,
}: Props) {
  const [text, setText] = useState('')
  const [cursor, setCursor] = useState(0)
  const composing = useRef(false)
  const result = useBirdSearch(text)
  const hits = result.hits
  const multiple = selection.length > 1
  const empty = photo.status === 'empty'
  const counts = new Map<string, number>()
  for (const p of selection) for (const b of p.birds) counts.set(b.id, (counts.get(b.id) ?? 0) + 1)
  const complete = (b: Bird) => counts.get(b.id) === selection.length
  const candidates = hits.filter((b) => !complete(b))
  const current = candidates[cursor] ?? candidates[0]
  const focused = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    focused.current?.scrollIntoView({ block: 'nearest' })
  }, [current?.id])
  function update(value: string) {
    setText(value)
    setCursor(0)
  }
  async function add(bird: Bird) {
    if (busy || complete(bird)) return
    if (await edit({ kind: 'add', ids: selection.map((p) => p.id), speciesId: bird.id })) {
      update('')
      input.current?.blur()
    }
  }
  return (
    <div className="annotations">
      {multiple && (
        <div className="batch-info">
          <span>将为所选 {selection.length} 张追加鸟种</span>
          <button onClick={clearSelection}>取消多选</button>
        </div>
      )}
      <div className="section-caption">
        <h3>
          <BirdIcon /> {multiple ? '当前照片的鸟种' : '照片中的鸟种'}
        </h3>
        <span className={'mark-state ' + photo.status}>{statusNames[photo.status]}</span>
      </div>
      {photo.birds.length > 0 && (
        <div className="tags">
          {photo.birds.map((b) => (
            <span className="tag" key={b.id} title={b.english + ' · ' + b.scientific}>
              {b.zh}
              {history.review.some((old) => old.id === b.id) && <small className="warn">待核对</small>}
              {!multiple && (
                <button
                  aria-label={'移除' + b.zh}
                  disabled={busy}
                  onClick={() => void edit({ kind: 'remove', id: photo.id, speciesId: b.id })}
                >
                  <X />
                </button>
              )}
            </span>
          ))}
        </div>
      )}
      <div className="picker">
        <div className="search">
          <Search />
          <input
            ref={input}
            role="combobox"
            aria-label="搜索并添加鸟种"
            aria-expanded={!!text}
            aria-controls="candidates"
            aria-activedescendant={current ? 'candidate-' + current.id : undefined}
            autoComplete="off"
            spellCheck={false}
            placeholder="搜索鸟名或学名"
            value={text}
            onChange={(e) => update(e.target.value)}
            onCompositionStart={() => {
              composing.current = true
            }}
            onCompositionEnd={() => {
              composing.current = false
            }}
            onKeyDown={(e) => {
              if (composing.current || isComposing(e.nativeEvent)) return
              if (e.key === 'Escape') {
                e.preventDefault()
                e.stopPropagation()
                update('')
                e.currentTarget.blur()
              } else if (e.key === 'Enter') {
                e.preventDefault()
                if (current) void add(current)
              } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && candidates.length) {
                e.preventDefault()
                setCursor(
                  (candidates.indexOf(current) + (e.key === 'ArrowDown' ? 1 : -1) + candidates.length) %
                    candidates.length,
                )
              }
            }}
          />
          {text ? (
            <button
              aria-label="清空鸟名"
              onClick={() => {
                update('')
                input.current?.focus()
              }}
            >
              <X />
            </button>
          ) : (
            <kbd>/</kbd>
          )}
        </div>
        {text && (
          <div id="candidates" role="listbox" className="candidates" aria-label="候选鸟种">
            {result.loading ? (
              <p>正在查询…</p>
            ) : result.error ? (
              <p className="warn">{result.error}</p>
            ) : hits.length === 0 ? (
              <p>没有匹配的鸟种</p>
            ) : (
              hits.map((b) => (
                <button
                  role="option"
                  aria-selected={current === b}
                  ref={current === b ? focused : null}
                  key={b.id}
                  id={'candidate-' + b.id}
                  title={b.zh + ' · ' + b.english + ' · ' + b.scientific}
                  disabled={busy || complete(b)}
                  onClick={() => void add(b)}
                >
                  <div className="min-w-0 flex-1">
                    <b className="truncate block">{b.zh}</b>
                    <small className="truncate block">{b.english && b.zh !== b.english ? b.english : b.scientific}</small>
                  </div>
                  {complete(b) ? <Check /> : <Plus />}
                </button>
              ))
            )}
          </div>
        )}
      </div>
      {!text && (
        <>
          <div className="recent-birds">
            <div className="section-caption">最近使用</div>
            <div className="tags">
              {history.recent.length ? (
                history.recent.map((b) => (
                  <button
                    key={b.id}
                    disabled={busy || complete(b)}
                    title={b.english + ' · ' + b.scientific}
                    onClick={() => void add(b)}
                  >
                    {complete(b) ? <Check /> : <Plus />}
                    {b.zh}
                  </button>
                ))
              ) : (
                <small>添加过的鸟种会出现在这里</small>
              )}
            </div>
          </div>
          {!multiple && (
            <div className="mark-actions">
              <button
                className="plain"
                title="追加上一张的鸟种 (Tab)"
                disabled={busy || !previous?.birds.some((b) => !complete(b))}
                onClick={() => previous && void edit({ kind: 'copy', id: photo.id, previous: previous.id })}
              >
                <Copy />
                沿用上一张
              </button>
              <button
                className="plain"
                title={photo.birds.length ? '请先移除已有鸟种' : '切换留空状态 (空格)'}
                disabled={busy || !!photo.birds.length}
                aria-pressed={empty}
                onClick={() => void edit({ kind: 'empty', id: photo.id, value: !empty })}
              >
                <CircleDashed />
                {empty ? '取消留空' : '确认留空'}
              </button>
            </div>
          )}
        </>
      )}
      <NoteEditor photo={photo} savedNote={savedNote} multiple={multiple} />
    </div>
  )
}
