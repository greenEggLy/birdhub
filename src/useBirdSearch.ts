import { useEffect, useState } from 'react'
import { normalizeBird } from './annotationLogic'
import { findBirds, type Bird, type SearchScope } from './library'

const noHits: Bird[] = []

export function useBirdSearch(text: string, scope: SearchScope = 'picker', revision?: unknown) {
  const term = normalizeBird(text)
  const [result, setResult] = useState<{ term: string; scope: SearchScope; hits: Bird[]; error?: string }>()
  useEffect(() => {
    if (!term) return
    let stale = false
    const timer = setTimeout(() => {
      findBirds(term, scope)
        .then((hits) => {
          if (!stale) setResult({ term, scope, hits })
        })
        .catch((e) => {
          if (!stale) setResult({ term, scope, hits: [], error: String(e) })
        })
    }, 80)
    return () => {
      stale = true
      clearTimeout(timer)
    }
  }, [term, scope, revision])
  if (!term || result?.term !== term || result.scope !== scope)
    return { hits: noHits, loading: !!term, error: undefined }
  return { ...result, loading: false }
}
