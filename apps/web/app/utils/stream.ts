import type { LiveEvent, SourceState } from '~/api/types'

export interface StreamSource { id: string, name: string, icon?: string | null, state: SourceState | 'search', count: number, tookMs: number, error: string | null }

/** Новое — в конец, повтор — на своё место: строки под пальцем не ездят */
export function mergeRows<T>(rows: T[], items: T[], key: (x: T) => string): T[] {
  const at = new Map(rows.map((r, i) => [key(r), i]))
  const out = [...rows]
  for (const x of items) {
    const i = at.get(key(x))
    if (i == null) at.set(key(x), out.push(x) - 1)
    else out[i] = x
  }
  return out
}
/** Порядок сервера; чего в нём нет — следом, как пришло */
export function rankRows<T>(rows: T[], order: string[], key: (x: T) => string): T[] {
  const at = new Map(order.map((id, i) => [id, i]))
  return rows.map((r, i) => ({ r, k: at.get(key(r)) ?? order.length + i })).sort((a, b) => a.k - b.k).map(x => x.r)
}
export function nextSources(list: StreamSource[], e: LiveEvent<unknown>): StreamSource[] {
  if (e.event === 'start') return e.data.sources.map(s => ({ ...s, state: 'search', count: 0, tookMs: 0, error: null }))
  if (e.event === 'source') return list.map(s => (s.id === e.data.id ? { ...s, state: e.data.state, count: e.data.count, tookMs: e.data.tookMs, error: e.data.error ?? null } : s))
  // Поток закончился, а про источник так и не сказали — ответа уже не будет
  if (e.event === 'end') return list.map(s => (s.state === 'search' || s.state === 'slow' ? { ...s, state: 'failed' } : s))
  return list
}
/** Ответа нет и уже не будет */
export const isSilent = (s: StreamSource) => s.state === 'failed' || s.state === 'resting' || s.state === 'offline' || s.state === 'account'
export const isSearching = (s: StreamSource) => s.state === 'search' || s.state === 'slow'
