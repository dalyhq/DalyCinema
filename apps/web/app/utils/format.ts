// Чистые функции форматирования: без Vue и словарей, чтобы проверялись bun test

export const NB = '\u00a0'

/** Какую из форм «серия | серии | серий» взять. Порядок форм — one, two, few, many, other: те, что у языка бывают с целыми числами */
export function pluralRule(lang: string) {
  const rules = new Intl.PluralRules(lang)
  const met = new Set(Array.from({ length: 201 }, (_, n) => rules.select(n)))
  const order = (['zero', 'one', 'two', 'few', 'many', 'other'] as const).filter(c => met.has(c))
  return (n: number, forms: number) => {
    const i = order.indexOf(rules.select(Math.abs(n)))
    return Math.min(i < 0 ? order.length : i, forms - 1)
  }
}

/** 1:34, 1:02:05 */
export function clock(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const r = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${r}` : `${m}:${r}`
}

/** «1:34», «1:02:05», «94» → миллисекунды; null — не время */
export function parseClock(text: string): number | null {
  const parts = text.trim().replace(',', '.').split(':')
  if (!parts[0] || parts.length > 3 || parts.some(p => !/^\d+(\.\d+)?$/.test(p))) return null
  return Math.round(parts.reduce((sum, p) => sum * 60 + Number(p), 0) * 1000)
}

/** Дата цифрами в выбранном порядке: 07.12.2026, 12/07/2026, 2026-12-07 */
export function dateBy(d: Date, order: 'dmy' | 'mdy' | 'ymd', year = true): string {
  const [y, m, n] = [String(d.getFullYear()), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')]
  return order === 'dmy' ? [n, m, year && y].filter(Boolean).join('.') : order === 'mdy' ? [m, n, year && y].filter(Boolean).join('/') : [year && y, m, n].filter(Boolean).join('-')
}

export interface RuntimeParts { h: number, m: number }
export function runtimeParts(ms: number): RuntimeParts {
  const min = Math.max(0, Math.round(ms / 60000))
  return { h: Math.floor(min / 60), m: min % 60 }
}

const UNITS: Record<string, string[]> = {
  ru: ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'],
  uk: ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'],
  en: ['B', 'KB', 'MB', 'GB', 'TB'],
}
export function bytes(n: number, locale = 'ru'): string {
  const units = UNITS[locale] ?? UNITS.en!
  let i = 0
  let v = Math.max(0, n)
  while (v >= 1000 && i < units.length - 1) { v /= 1024; i++ }
  const digits = i < 2 || v >= 100 ? 0 : v >= 10 ? 1 : 2
  return `${v.toLocaleString(locale, { maximumFractionDigits: digits })}${NB}${units[i]}`
}

export function decimal(n: number, locale = 'ru', digits = 1): string {
  return n.toLocaleString(locale, { minimumFractionDigits: digits, maximumFractionDigits: digits })
}

/** 2×07 */
export const episodeCode = (season: number, episode: number) => `${season}×${String(episode).padStart(2, '0')}`

const CODECS: Record<string, string> = {
  h264: 'H.264', hevc: 'HEVC', av1: 'AV1', vp9: 'VP9', mpeg4: 'MPEG-4', mpeg2video: 'MPEG-2', vc1: 'VC-1',
  aac: 'AAC', ac3: 'AC-3', eac3: 'E-AC-3', dts: 'DTS', truehd: 'TrueHD', flac: 'FLAC', opus: 'Opus', mp3: 'MP3', vorbis: 'Vorbis', alac: 'ALAC',
}
export const codecName = (c: string) => CODECS[c.toLowerCase()] ?? (c.startsWith('pcm') ? 'PCM' : c.toUpperCase())
export const channelsName = (n: number) => (n === 1 ? '1.0' : n === 2 ? '2.0' : n === 3 ? '2.1' : n === 6 ? '5.1' : n === 7 ? '6.1' : n === 8 ? '7.1' : String(n))

export const initials = (name: string) => name.split(/\s+/).filter(Boolean).map(w => w[0]).slice(0, 2).join('').toUpperCase()

export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v))
// Размеры, которые отдаёт TMDB; крупнее — только оригинал
const TMDB_SIZES = [185, 342, 500, 780, 1280]
/** Картинка шириной не меньше `w` точек экрана. `q` в адресе меняется вместе со сжатием на сервере: браузер хранит картинки год */
export function imgUrl(url: string | null | undefined, w: number) {
  if (!url) return undefined
  if (url.startsWith('/api/images/')) return `${url}?w=${w}&q=2`
  const tmdb = /^(https:\/\/image\.tmdb\.org\/t\/p\/)(?:w(?:342|500|780|1280)|original)(\/.+\.jpg)$/.exec(url)
  if (!tmdb) return url
  const size = TMDB_SIZES.find(s => s >= w)
  return `${tmdb[1]}${size ? `w${size}` : 'original'}${tmdb[2]}`
}
/** Варианты под плотность экрана: `w` — ширина места в точках CSS */
export function imgSet(url: string | null | undefined, w: number) {
  const list = [1, 2, 3].map(d => [imgUrl(url, w * d), d] as const)
  return !url || list[0]![0] === list[1]![0] && list[1]![0] === list[2]![0] ? undefined : list.map(([u, d]) => `${u} ${d}x`).join(', ')
}
/** На телефоне широкая картинка заполняет высокое место и видна не вся: нужна вдвое шире экрана */
export const WIDE = '(max-width: 700px) 200vw, 100vw'
/** Картинка во всю ширину окна */
export function imgWide(url: string | null | undefined) {
  if (!url || imgUrl(url, 1280) === imgUrl(url, 2560)) return undefined
  return [780, 1280, 1920, 2560].map(w => [imgUrl(url, w), w] as const).filter(([u], i, all) => u !== all[i - 1]?.[0]).map(([u, w]) => `${u} ${w}w`).join(', ')
}
/** 2160 → 4K, 1080 → 1080p */
/** Кадр шириной 1916 точек даёт 1077 — это тоже 1080p */
/** Чёткость самого видео. Ступень считает 1600×900 как 1080, а человеку говорим правду */
export const pictureHeight = (v: { width: number, height: number, quality?: number }) => { const h = Math.max(v.height, v.width * 9 / 16); return h > 860 && h <= 940 ? 900 : v.quality ?? v.height }
export const heightName = (h: number) => (h >= 2000 ? '4K' : `${h > 1000 && h < 1200 ? 1080 : h > 700 && h < 740 ? 720 : h}p`)
