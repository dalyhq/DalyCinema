import type { Release, TitleRelease } from '~/api/types'

/** Ступени качества, лучшие первыми; «?» — не указано */
export const QUALITIES = ['4K', '1080p', '720p', 'SD', '?'] as const
export type Quality = typeof QUALITIES[number]
type Picture = Pick<Release, 'height' | 'sd' | 'rip' | 'hdr'>

export function qualityOf(r: Picture): Quality {
  if (!r.height) return r.sd ? 'SD' : '?'
  return r.height >= 1300 ? '4K' : r.height > 800 ? '1080p' : r.height >= 700 ? '720p' : 'SD'
}
/** «4K · HDR · WEB-DL», «900p · BDRip», «SD · DVDRip»; пусто — не указано ничего */
export function pictureOf(r: Picture): string[] {
  const size = r.height ? (r.height >= 2000 ? '4K' : `${r.height}p`) : r.sd ? 'SD' : null
  return [size, r.hdr && (r.hdr === 'dv' ? 'Dolby Vision' : r.hdr === 'hdr10+' ? 'HDR10+' : r.hdr === 'hlg' ? 'HLG' : 'HDR'), r.rip].filter((x): x is string => !!x)
}

/** Чем озвучено: «k:dub» — вид перевода, «s:Имя» — студия, «original» — есть звук оригинала */
export function voicesOf(r: Pick<Release, 'voice' | 'original' | 'studios' | 'inside'>): string[] {
  const heard = (r.inside?.audio ?? []).flatMap(a => [a.voice && a.voice !== 'original' && `k:${a.voice}`, a.voice === 'original' && 'original', a.studio && `s:${a.studio}`])
  return [...new Set([r.voice && `k:${r.voice}`, r.original && 'original', ...r.studios.map(s => `s:${s}`), ...heard].filter((x): x is string => !!x))]
}

export function tally(keys: string[]): Map<string, number> {
  const n = new Map<string, number>()
  for (const k of keys) n.set(k, (n.get(k) ?? 0) + 1)
  return n
}

export type ReleaseSort = 'best' | 'seeders' | 'size'
/** Порядок до ответа всех источников — по оценке сервера; у старого сервера её нет, и порядок не меняется */
export function sortReleases<T extends Pick<TitleRelease, 'score' | 'seeders' | 'sizeBytes'>>(rows: T[], by: ReleaseSort): T[] {
  const value = (r: T) => (by === 'seeders' ? r.seeders ?? -1 : by === 'size' ? r.sizeBytes : r.score ?? 0)
  return [...rows].sort((a, b) => value(b) - value(a))
}
