// Отбор во «всём кино» и свои полки: адрес ↔ состояние ↔ запрос. Чистая логика — проверяется bun test
import type { OwnShelf } from '~/api/types'

const LISTS = ['genres', 'withoutGenres'] as const
const SINGLE = ['yearFrom', 'yearTo', 'minRating', 'country', 'minutesFrom', 'minutesTo', 'status', 'studio', 'kind'] as const
export type ExploreFilter = Record<(typeof LISTS)[number], string[]> & Record<(typeof SINGLE)[number], string> & { unseen: boolean }
/** genre и year — из ссылок прежних версий */
export const EXPLORE_KEYS: string[] = [...LISTS, ...SINGLE, 'unseen', 'genre', 'year']

type Query = Record<string, unknown>
const text = (v: unknown) => (Array.isArray(v) ? v.join(',') : v == null ? '' : String(v))
export function readExplore(q: Query): ExploreFilter {
  const f = { unseen: text(q.unseen) === 'true' } as Record<string, unknown>
  for (const k of LISTS) f[k] = text(q[k]).split(',').filter(Boolean)
  for (const k of SINGLE) f[k] = text(q[k])
  const [from = '', to = from] = text(q.year).split('-')
  f.yearFrom ||= from
  f.yearTo ||= to
  if (!(f.genres as string[]).length) f.genres = text(q.genre).split(',').filter(Boolean)
  return f as ExploreFilter
}
/** Правка отбора для адреса: прежние ключи при этом уходят */
export function writeExplore(f: ExploreFilter): Record<string, string | undefined> {
  const out: Record<string, string | undefined> = { genre: undefined, year: undefined }
  for (const [k, v] of Object.entries(f)) out[k] = Array.isArray(v) ? v.join(',') || undefined : v === true ? 'true' : v || undefined
  return out
}
export const exploreQuery = (f: ExploreFilter) => Object.fromEntries(Object.entries(writeExplore(f)).filter(([, v]) => v)) as Record<string, string>
export const exploreCount = (f: ExploreFilter) => f.genres.length + f.withoutGenres.length + [f.yearFrom || f.yearTo, f.minutesFrom || f.minutesTo, f.minRating, f.country, f.status, f.studio, f.kind, f.unseen].filter(Boolean).length

/** Готовые отрезки длины: у серий свои. «от-до» в минутах, край может быть пустым */
export const lengths = (episodes: boolean) => (episodes ? ['-30', '30-50', '50-'] : ['-90', '90-120', '120-'])

const SEEN = ['unplayed', 'inProgress', 'watched']
const pairs = (q: string) => [...new URLSearchParams(q)].filter(([, v]) => v)
/** Один и тот же отбор, в каком бы порядке ни шли параметры */
export const sameQuery = (a: string, b: string) => { const s = (q: string) => pairs(q).map(p => p.join('=')).sort().join('&'); return s(a) === s(b) }
/** Страница раздела с отбором полки */
export function ownPath(s: OwnShelf) {
  const query: Record<string, string> = s.source === 'server' ? { on: 'server' } : {}
  for (const [k, v] of pairs(s.query)) { if (s.source === 'server' && SEEN.includes(k)) query.seen = k; else query[k] = v }
  return { path: `/${s.section}`, query: { ...query, shelf: s.id } }
}
