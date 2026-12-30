import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import {
  AlertTriangle,
  Archive,
  ArrowLeft,
  ArrowRight,
  CheckCircle2,
  Database,
  Download,
  FileInput,
  FolderOpen,
  History,
  LoaderCircle,
  Network,
  RotateCcw,
  ShieldCheck,
  X,
} from 'lucide-react'
import { getSnapshot, humanSize, reveal, shortPath, type Snapshot } from './library'
import { prepareNotes } from './notes'

export type SettingsTab = 'backup' | 'catalogue' | 'storage'
type Operation = 'restore' | 'update' | 'rollback' | 'builtin'
type Backup = { name: string; size: number; modified: number }
type Summary = {
  photos: number
  files: number
  species: number
  notes: number
  featured: number
  covers: number
}
type Status = {
  release: string
  total: number
  previous: string | null
  builtin: string
  installed: boolean
  library: Summary
  backups: Backup[]
  directory: string
}
type Plan = {
  token: string
  operation: Operation
  source: string
  current: string
  release: string
  added: number
  removed: number
  renamed: number
  total: number
  packed: boolean
  library: Summary
  changes: { id: string; before: string; after: string | null; photos: number }[]
}
type Props = {
  initial: SettingsTab
  data: Snapshot
  close: () => void
  savedNote: (id: number, note: string) => void
  refreshed: (data: Snapshot, restored: boolean) => void
  review: (id: string) => void
}
const sections = [
  { id: 'backup', name: '备份与恢复', icon: Archive },
  { id: 'catalogue', name: '鸟种名录', icon: Network },
  { id: 'storage', name: '图库信息', icon: Database },
] as const
const metrics = [
  ['photos', '照片'],
  ['files', '文件'],
  ['species', '鸟种'],
  ['notes', '备注'],
  ['featured', '精选'],
  ['covers', '手选封面'],
] as const
const fmt = (n: number) => n.toLocaleString('zh-CN')
const when = (b: Backup) => new Date(b.modified * 1000).toLocaleString('zh-CN', { hour12: false })
const reason = (b: Backup) =>
  b.name.endsWith('-before-restore.birdhub')
    ? '恢复前自动备份'
    : b.name.endsWith('-before-catalogue.birdhub')
      ? '名录切换前自动备份'
      : '手动备份'
const operationName = {
  restore: '恢复图库',
  update: '更新名录',
  rollback: '回退名录',
  builtin: '使用内置名录',
}
const status = () => invoke<Status>('maintenance_status')

function Totals({ summary }: { summary: Summary }) {
  return (
    <div className="settings-counts">
      {metrics.map(([k, name]) => (
        <div key={k}>
          <strong>{fmt(summary[k])}</strong>
          <span>{name}</span>
        </div>
      ))}
    </div>
  )
}

function PreviewChange({ plan, now }: { plan: Plan; now: Status }) {
  const restore = plan.operation === 'restore'
  const unmatched = plan.changes.filter((item) => item.after === null).length
  return (
    <>
      <h2>{operationName[plan.operation]}前检查</h2>
      {restore ? (
        <>
          <p className="storage-path">{plan.source}</p>
          <table className="compare">
            <thead>
              <tr>
                <th>图库记录</th>
                <th>当前</th>
                <th>恢复后</th>
              </tr>
            </thead>
            <tbody>
              {metrics.map(([k, n]) => (
                <tr key={k}>
                  <td>{n}</td>
                  <td>{fmt(now.library[k])}</td>
                  <td>{fmt(plan.library[k])}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p>
            {plan.packed ? '同时恢复备份内的名录 ' + plan.release : '旧版数据库不含名录，将沿用当前名录。'}
          </p>
        </>
      ) : (
        <>
          <div className="version-change">
            <span>{plan.current}</span>
            <ArrowRight />
            <strong>{plan.release}</strong>
          </div>
          <p>
            目标名录共 {fmt(plan.total)} 种，新增 {fmt(plan.added)} 种，移出 {fmt(plan.removed)} 种，名称变化{' '}
            {fmt(plan.renamed)} 种。
          </p>
          {plan.operation === 'update' && <p className="storage-path">{plan.source}</p>}
        </>
      )}
      {plan.changes.length > 0 && (
        <>
          <h3>涉及已标注鸟种 {plan.changes.length} 种</h3>
          <div className="settings-rows">
            {plan.changes.map((c) => (
              <div className="settings-row" key={c.id}>
                <div title={c.id}>
                  {c.before}
                  <ArrowRight />
                  <span className={c.after ? '' : 'warn'}>{c.after ?? '保留原标注，待核对'}</span>
                </div>
                <span>{fmt(c.photos)} 张</span>
              </div>
            ))}
          </div>
        </>
      )}
      {unmatched > 0 && (
        <p className="warn">
          {unmatched} 个鸟种在目标名录中找不到原 ID。原照片和标签保留在图库，可在「鸟种名录」逐张核对。
        </p>
      )}
      <div className="safety">
        <ShieldCheck />
        <span>
          {restore
            ? '恢复会替换当前图库记录，无法与现有记录合并。原照片保持不变。'
            : '按 Avibase ID 延续关联，保留照片备注、精选与手选封面。'}
          操作前会自动备份当前图库。备份失败时会停止操作。
        </span>
      </div>
    </>
  )
}

export function Settings({ initial, data, close, savedNote, refreshed, review }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const pane = useRef<HTMLDivElement>(null)
  const [tab, setTab] = useState<SettingsTab>(initial)
  const [now, setNow] = useState<Status>()
  const [plan, setPlan] = useState<Plan>()
  const [busy, setBusy] = useState('')
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const lock = useRef(false)

  async function run(label: string, task: () => Promise<void>) {
    if (lock.current) return
    lock.current = true
    setBusy(label)
    setMessage('')
    setError('')
    try {
      await task()
    } catch (e) {
      setError(String(e))
    } finally {
      lock.current = false
      setBusy('')
    }
  }
  function refresh() {
    void run('读取图库', async () => setNow(await status()))
  }
  useEffect(() => {
    dialog.current?.showModal()
    refresh()
  }, [])
  useEffect(() => {
    if (pane.current) pane.current.scrollTop = 0
  }, [tab, plan])
  function backup(external: boolean) {
    void run('正在备份并校验', async () => {
      await prepareNotes(data.photos, savedNote)
      const saved = await invoke<Backup | null>('create_backup', { external })
      if (!saved) return
      setMessage((external ? '已导出到所选目录，' : '已在本机创建备份，') + saved.name)
      setNow(await status())
      if (pane.current) pane.current.scrollTop = 0
    })
  }
  function check(operation: Operation, name?: string) {
    void run(operation === 'restore' ? '正在检查备份' : '正在核对名录和已有标注', async () => {
      await prepareNotes(data.photos, savedNote)
      const before = await status()
      const next = await invoke<Plan | null>('check_change', { operation, name: name ?? null })
      setNow(before)
      if (next) setPlan(next)
    })
  }
  function finish(confirm: boolean) {
    if (!plan) return
    void run(confirm ? '正在自动备份并应用更改' : '取消操作', async () => {
      const { token, operation } = plan
      try {
        const saved = await invoke<Backup | null>('finish_change', { token, confirm })
        if (saved) {
          setMessage(operationName[operation] + '成功。操作前的记录已保存在本机备份中。')
          const snapshot = await getSnapshot()
          refreshed(snapshot, operation === 'restore')
          setNow(await status())
        }
      } finally {
        setPlan(undefined)
      }
    })
  }
  function exit() {
    if (lock.current) return
    if (plan) finish(false)
    else close()
  }
  return (
    <dialog
      className="settings"
      aria-label="设置"
      ref={dialog}
      onCancel={(e) => {
        e.preventDefault()
        exit()
      }}
    >
      <header>
        <h2>设置</h2>
        <button className="icon" aria-label={plan ? '取消预览' : '关闭设置'} disabled={!!busy} onClick={exit}>
          <X />
        </button>
      </header>
      {!plan && (
        <div className="settings-tabs">
          {sections.map(({ id, name, icon: Icon }) => (
            <button
              key={id}
              aria-pressed={id === tab}
              disabled={!!busy}
              onClick={() => {
                setTab(id)
                setError('')
                setMessage('')
              }}
            >
              <Icon />
              {name}
              {id === 'catalogue' && data.history.review.length > 0 && (
                <span className="warn">{data.history.review.length}</span>
              )}
            </button>
          ))}
        </div>
      )}
      {(busy || error || message) && (
        <div className={'settings-feedback' + (error ? ' warn' : '')} role="status">
          {busy ? <LoaderCircle className="spin" /> : error ? <AlertTriangle /> : <CheckCircle2 />}
          <span>{busy ? busy + '…' : error || message}</span>
          {!busy && !now && (
            <button className="link" onClick={refresh}>
              重试
            </button>
          )}
        </div>
      )}
      <div className="settings-pane" ref={pane}>
        {plan && now ? (
          <PreviewChange plan={plan} now={now} />
        ) : tab === 'backup' ? (
          <>
            <h2>备份图库</h2>
            <p>
              将目录、标注、备注、精选、封面和当前名录保存到一个 .birdhub
              文件。请另行备份原始照片，预览缓存可重新生成。
            </p>
            {now && <Totals summary={now.library} />}
            <div className="settings-actions">
              <button className="primary" disabled={!!busy} onClick={() => backup(false)}>
                <Archive />
                立即备份
              </button>
              <button className="plain" disabled={!!busy} onClick={() => backup(true)}>
                <Download />
                备份到其他目录
              </button>
            </div>
            <div className="settings-divider" />
            <div className="settings-row bar">
              <h2>本机备份</h2>
              <button className="link" disabled={!!busy} onClick={() => check('restore')}>
                <FileInput />
                从文件恢复
              </button>
            </div>
            {now && !now.backups.length && (
              <p className="no-backups">
                还没有本机备份。已有 .birdhub 文件或旧版图库数据库时，可从文件恢复。
              </p>
            )}
            {now && (
              <div className="settings-rows">
                {now.backups.map((b) => (
                  <div className="settings-row" key={b.name}>
                    <div className="backup-meta" title={b.name}>
                      <b>{when(b)}</b>
                      <span>
                        {reason(b)}　·　{humanSize(b.size)}
                      </span>
                    </div>
                    <button
                      className="icon"
                      title="定位备份文件"
                      aria-label={'定位备份 ' + when(b)}
                      disabled={!!busy}
                      onClick={() => void run('定位备份', () => invoke('reveal_backup', { name: b.name }))}
                    >
                      <FolderOpen />
                    </button>
                    <button
                      className="plain"
                      title={b.name}
                      disabled={!!busy}
                      onClick={() => check('restore', b.name)}
                    >
                      <History />
                      恢复
                    </button>
                  </div>
                ))}
              </div>
            )}
          </>
        ) : tab === 'catalogue' ? (
          <>
            <h2>离线鸟种名录</h2>
            {now && (
              <div className="catalogue-version">
                <Network />
                <div>
                  <b>{now.release}</b>
                  <span>
                    {fmt(now.total)} 个鸟种　·　{now.installed ? '本机名录' : '应用内置'}
                  </span>
                </div>
              </div>
            )}
            <p>内置 AviList 提供英文名和学名。中文、拼音和地区筛选可通过本机的扩展名录启用。</p>
            <p>选择由 BirdHub 构建的 taxonomy.db，先检查分类结构、检索词和已标注鸟种的变化，再确认切换。</p>
            <div className="settings-actions">
              <button className="primary" disabled={!!busy} onClick={() => check('update')}>
                <FileInput />
                选择名录文件
              </button>
              {now?.previous && (
                <button className="plain" disabled={!!busy} onClick={() => check('rollback')}>
                  <RotateCcw />
                  回退到 {now.previous}
                </button>
              )}
              {now?.installed && (
                <button className="link" disabled={!!busy} onClick={() => check('builtin')}>
                  使用内置名录
                </button>
              )}
            </div>
            <div className="settings-divider" />
            <h2>待核对的鸟种</h2>
            {data.history.review.length ? (
              <>
                <p>当前名录中没有以下旧标识。请查看原照片，确认后添加正确的鸟种，再移除旧标签。</p>
                <div className="settings-rows">
                  {data.history.review.map((bird) => {
                    const count = data.photos.filter((p) => p.birds.some((b) => b.id === bird.id)).length
                    return (
                      <div className="settings-row" key={bird.id}>
                        <div className="backup-meta">
                          <b>{bird.zh}</b>
                          <span>
                            {bird.scientific} · {bird.id}
                          </span>
                        </div>
                        <button className="plain" disabled={!!busy} onClick={() => review(bird.id)}>
                          查看 {count} 张照片
                          <ArrowRight />
                        </button>
                      </div>
                    )
                  })}
                </div>
              </>
            ) : (
              <p>暂无需要核对的标注。</p>
            )}
          </>
        ) : (
          <>
            <h2>图库信息</h2>
            {now && <Totals summary={now.library} />}
            <h3>图库数据库</h3>
            <p className="storage-path">{shortPath(data.db)}</p>
            <button
              className="plain"
              disabled={!!busy || !data.db}
              onClick={() => void run('定位数据库', () => reveal(null))}
            >
              <FolderOpen />
              定位数据库
            </button>
            <h3>本机备份目录</h3>
            <p className="storage-path">{now && shortPath(now.directory)}</p>
            <h3>预览缓存</h3>
            <p className="storage-path">{shortPath(data.cache)}</p>
            <p>BirdHub 0.6.1　·　所有照片和记录仅在本机处理</p>
          </>
        )}
      </div>
      {plan && (
        <div className="settings-actions confirmation">
          <button className="plain" autoFocus disabled={!!busy} onClick={() => finish(false)}>
            <ArrowLeft />
            取消
          </button>
          <button className="primary" disabled={!!busy} onClick={() => finish(true)}>
            {plan.operation === 'restore' ? '确认恢复并替换图库' : '确认' + operationName[plan.operation]}
          </button>
        </div>
      )}
    </dialog>
  )
}
