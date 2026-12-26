import type { Library } from '~/api/types'

export const LIBRARY_ICONS = { movies: 'ph:film-slate', series: 'ph:television-simple', anime: 'ph:sparkle' } as const
/** Старый сервер знает только одну папку */
export const libraryPaths = (l: Pick<Library, 'path' | 'paths'>) => (l.paths?.length ? l.paths : [l.path])
/** Одна папка внутри другой: файлы попали бы в медиатеку дважды */
export const pathClash = (path: string, others: string[]) => others.find(o => o === path || path.startsWith(`${o.replace(/\/$/, '')}/`) || o.startsWith(`${path.replace(/\/$/, '')}/`))
export const LANGS = ['ru', 'uk', 'en', 'be', 'de', 'es', 'fr', 'it', 'pl', 'pt', 'tr', 'ja', 'ko', 'zh'] as const
export const COUNTRIES = ['RU', 'UA', 'US', 'GB', 'DE', 'FR', 'PL', 'JP', 'KR'] as const
