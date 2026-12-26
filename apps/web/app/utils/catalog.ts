// Фильтры каталога: адрес ↔ состояние ↔ запрос к API. Чистая логика — проверяется bun test
import type { CatalogSize, Facets, HomeSettings, PlayerSettings, Settings, SettingsPatch, SubtitleStyle, TogetherSettings, UpscaleSettings } from '~/api/types'

export const FILTER_LISTS = ['genres', 'withoutGenres', 'studios', 'countries', 'tags', 'ageRatings', 'resolution', 'audioLang', 'dub', 'subLang'] as const
export type FilterList = (typeof FILTER_LISTS)[number]
const FLAGS = ['hdr', 'liked', 'dubbed'] as const
const SINGLE = ['seen', 'status', 'library', 'yearFrom', 'yearTo', 'minutesFrom', 'minutesTo', 'minRating', 'letter'] as const
export type Seen = '' | 'unplayed' | 'inProgress' | 'watched'
export type CatalogFilters = Record<FilterList, string[]> & Record<(typeof FLAGS)[number], boolean> & Record<Exclude<(typeof SINGLE)[number], 'seen'>, string> & { seen: Seen }
export const FILTER_KEYS: string[] = [...FILTER_LISTS, ...FLAGS, ...SINGLE]
export const SORTS = ['added', 'title', 'released', 'year', 'rating', 'critic', 'played', 'plays', 'runtime', 'size', 'random'] as const
export type SortKey = (typeof SORTS)[number]

/** Списки идут через запятую, поэтому запятая внутри имени — %2C */
export const facetValue = (name: string) => name.replaceAll(',', '%2C')
export const facetName = (value: string) => value.replaceAll('%2C', ',')

type Query = Record<string, unknown>
const text = (v: unknown) => (Array.isArray(v) ? v.join(',') : v == null ? '' : String(v))
export function readFilters(q: Query): CatalogFilters {
  const f = {} as Record<string, unknown>
  for (const k of FILTER_LISTS) f[k] = text(q[k]).split(',').filter(Boolean)
  for (const k of FLAGS) f[k] = text(q[k]) === 'true'
  for (const k of SINGLE) f[k] = text(q[k])
  if (!['unplayed', 'inProgress', 'watched'].includes(f.seen as string)) f.seen = ''
  return f as CatalogFilters
}
/** Только заданное: пустого в адресе нет */
export function writeFilters(f: Partial<CatalogFilters>): Record<string, string | undefined> {
  const out: Record<string, string | undefined> = {}
  for (const [k, v] of Object.entries(f)) out[k] = Array.isArray(v) ? v.join(',') || undefined : v === true ? 'true' : v || undefined
  return out
}
/** Запрос к GET /api/titles. plain — сервер без facets: он знает один жанр и отрезок лет */
export function filterQuery(f: CatalogFilters, plain = false): Record<string, string> {
  const { seen, ...rest } = f
  const q = Object.fromEntries(Object.entries(writeFilters(rest)).filter(([, v]) => v)) as Record<string, string>
  if (seen) q[seen] = 'true'
  if (!plain) return q
  const out: Record<string, string> = {}
  if (f.genres[0]) out.genre = facetName(f.genres[0])
  if (f.yearFrom || f.yearTo) out.year = `${f.yearFrom || 1880}-${f.yearTo || 2100}`
  if (seen) out.watched = String(seen === 'watched')
  return out
}
export const filterCount = (f: CatalogFilters) => FILTER_LISTS.reduce((n, k) => n + f[k].length, 0) + Number(f.hdr) + Number(f.liked) + Number(f.dubbed) + Number(!!(f.minutesFrom || f.minutesTo)) + Number(!!f.seen) + Number(!!f.status) + Number(!!f.library) + Number(!!(f.yearFrom || f.yearTo)) + Number(!!f.minRating) + Number(!!f.letter)
export const facetsOf = (facets: Facets | null | undefined, k: FilterList) => (!facets ? [] : k === 'resolution' ? facets.resolutions : k === 'audioLang' ? facets.audioLangs : k === 'subLang' ? facets.subLangs : k === 'dub' ? facets.dubs : k === 'withoutGenres' ? facets.genres : facets[k])
/** Жанры и страны, названные словом, — теми значениями, что стоят в списках сервера */
export function knownFilters(f: CatalogFilters, facets: Facets | null | undefined): CatalogFilters {
  const known = (k: 'genres' | 'withoutGenres' | 'countries') => {
    const list = facetsOf(facets, k)
    return [...new Set(f[k].map(v => (list.some(x => x.value === v) ? v : list.find(x => x.name === facetName(v))?.value ?? v)))]
  }
  return { ...f, genres: known('genres'), withoutGenres: known('withoutGenres'), countries: known('countries') }
}
/** Названия и буквы удобнее по возрастанию, остальное — от большего */
export const defaultOrder = (s: SortKey) => (s === 'title' ? 'asc' : 'desc')
/** Буквы строкой: кириллица и латиница по алфавиту, цифры — в начале */
export const letterRow = (letters: string[]) => [...letters].sort((a, b) => (a === '#' ? -1 : b === '#' ? 1 : a.localeCompare(b, 'ru')))
/** Ширина постера в сетке: под неё берём картинку */
export const POSTER_W: Record<CatalogSize, number> = { s: 150, m: 200, l: 280 }

/** Отмечаемое подряд с Shift: всё между прошлым нажатием и этим */
export function rangeIds(order: string[], from: string | null, to: string): string[] {
  const a = from ? order.indexOf(from) : -1
  const b = order.indexOf(to)
  if (a < 0 || b < 0) return [to]
  return order.slice(Math.min(a, b), Math.max(a, b) + 1)
}

// ─── Настройки человека: чего сервер не прислал, то по умолчанию ───
export const SUB_STYLE: SubtitleStyle = { size: 100, font: 'default', color: '#ffffff', background: '#000000', opacity: 0, outline: 'outline', position: 9 }
export const PLAYER: PlayerSettings = { skipBackMs: 10_000, skipForwardMs: 10_000, stillWatching: 4, rememberSpeed: false, speed: 1, showRemaining: true, autoFullscreen: false, maxBitrate: { home: null, away: null } }
export const UPSCALE: UpscaleSettings = { mode: 'off', clean: false }
export const TOGETHER: TogetherSettings = { stickers: true, stickerSound: true, chatOver: true }
export const HOME: HomeSettings = { sections: [], hideWatched: false, rows: [] }
type Full = Settings & Required<Pick<Settings, 'home' | 'catalog' | 'subtitleStyle' | 'player' | 'upscale' | 'together' | 'dates' | 'reduceMotion' | 'noSpoilers'>>
export function fullSettings(s: Settings): Full {
  return {
    ...s,
    home: { ...HOME, ...s.home }, catalog: { view: 'poster', size: 'm', ...s.catalog }, subtitleStyle: { ...SUB_STYLE, ...s.subtitleStyle },
    player: { ...PLAYER, ...s.player, maxBitrate: { ...PLAYER.maxBitrate, ...s.player?.maxBitrate } }, upscale: { ...UPSCALE, ...s.upscale }, together: { ...TOGETHER, ...s.together }, dates: s.dates ?? 'auto', reduceMotion: s.reduceMotion ?? false, noSpoilers: s.noSpoilers ?? false,
  }
}
/** Как на сервере: части сливаются, списки и значения заменяются */
export function mergeSettings(s: Settings, patch: SettingsPatch): Settings {
  const out = { ...s } as Record<string, unknown>
  for (const [k, v] of Object.entries(patch)) out[k] = v && typeof v === 'object' && !Array.isArray(v) ? { ...out[k] as object, ...v } : v
  return out as unknown as Settings
}
