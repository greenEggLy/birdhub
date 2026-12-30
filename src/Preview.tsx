import { useEffect, useRef, useState } from 'react'
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { ImageOff, LoaderCircle } from 'lucide-react'
import { previewQueue } from './previewQueue'
import type { Photo, Version } from './library'

type Size = 'strip' | 'cover' | 'annotate' | 'detail'
export type ImageResult = { url: string; width: number; height: number; version: Version }
const request = previewQueue((file: Version, size: Size) =>
  invoke<{ path: string; width: number; height: number }>('preview', { fileId: file.id, size }),
)

export function usePreview(files: Version[], size: Size, enabled = true, selected?: number, priority = 1) {
  const [state, setState] = useState<{ key: string; image?: ImageResult; error?: string }>()
  const key = files.map((v) => v.id).join('-') + '/' + size + '/' + (selected ?? '')
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    let current: ReturnType<typeof request> | undefined
    async function load() {
      let error = '没有可用的文件版本'
      for (const version of files) {
        if (cancelled) return
        if (selected !== undefined ? selected !== version.id : version.issue) continue
        try {
          current = request(version, size, priority)
          const p = await current.result
          if (!cancelled && p)
            setState({
              key,
              image: { url: convertFileSrc(p.path), width: p.width, height: p.height, version },
            })
          return
        } catch (e) {
          error = String(e)
        }
      }
      if (!cancelled) setState({ key, error })
    }
    void load()
    return () => {
      cancelled = true
      current?.release()
    }
  }, [files, key, size, enabled, selected, priority])
  return state?.key === key ? state : undefined
}

const observed = new Map<Element, (visible: boolean) => void>()
const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) observed.get(entry.target)?.(entry.isIntersecting)
  },
  { rootMargin: '150px' },
)

export function Thumbnail({
  photo,
  online,
  small = false,
  backdrop = false,
}: {
  photo: Photo
  online: boolean
  small?: boolean
  backdrop?: boolean
}) {
  const ref = useRef<HTMLSpanElement>(null)
  const [visible, setVisible] = useState(false)
  const [broken, setBroken] = useState(false)
  useEffect(() => {
    const el = ref.current!
    observed.set(el, setVisible)
    observer.observe(el)
    return () => {
      observer.unobserve(el)
      observed.delete(el)
    }
  }, [])
  const state = usePreview(photo.files, small ? 'strip' : 'cover', visible && online)
  return (
    <span ref={ref} className="thumbnail">
      {!online || state?.error || broken ? (
        <ImageOff size={19} />
      ) : visible && state?.image ? (
        <>
          {backdrop && (
            <img
              className="photo-backdrop"
              alt=""
              aria-hidden="true"
              draggable={false}
              src={state.image.url}
            />
          )}
          <img alt={photo.stem} draggable={false} src={state.image.url} onError={() => setBroken(true)} />
        </>
      ) : (
        visible && <LoaderCircle className="spin" size={17} />
      )}
    </span>
  )
}
