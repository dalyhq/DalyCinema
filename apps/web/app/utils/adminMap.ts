// Карта управления: разделы и настройки. По ней строятся меню, страницы настроек и поиск
export interface AdminGroup { id: string, icon: string, pages: { id: string, to: string }[] }
const page = (id: string, to = `/admin/${id}`) => ({ id, to })

/** Подписи — `adm.page.<id>`, `adm.group.<id>`; слова для поиска — `adm.words.<id>` */
export const ADMIN_GROUPS: AdminGroup[] = [
  { id: 'overview', icon: 'ph:gauge', pages: [page('overview', '/admin')] },
  { id: 'people', icon: 'ph:users', pages: [page('people'), page('invites', '/admin/people/invites'), page('presets', '/admin/people/presets'), page('reports')] },
  { id: 'library', icon: 'ph:folders', pages: [page('libraries'), page('files'), page('studios')] },
  { id: 'releases', icon: 'ph:plugs-connected', pages: [page('sources'), page('agent'), page('profiles'), page('blocklist')] },
  { id: 'following', icon: 'ph:binoculars', pages: [page('missing'), page('history')] },
  { id: 'plugins', icon: 'ph:puzzle-piece', pages: [page('plugins'), page('catalog', '/admin/plugins/catalog'), page('providers', '/admin/plugins/providers')] },
  { id: 'advice', icon: 'ph:thumbs-up', pages: [page('advice', '/admin/taste')] },
  { id: 'settings', icon: 'ph:sliders-horizontal', pages: [page('general', '/admin/settings/general'), page('info', '/admin/settings/info'), page('playback', '/admin/settings/playback'), page('downloads', '/admin/settings/downloads'), page('hub'), page('webhooks'), page('push')] },
  { id: 'server', icon: 'ph:hard-drives', pages: [page('system'), page('problems'), page('jobs'), page('schedule'), page('flow'), page('logs'), page('audit'), page('keys'), page('backup')] },
]

/** Страницы модуля загрузок. Домашний агент нужен и плагинам описаний, поэтому без загрузок он просто переезжает к серверу */
const DOWNLOADS = ['sources', 'profiles', 'blocklist', 'missing', 'history', 'downloads']
export function adminGroups(downloads: boolean): AdminGroup[] {
  if (downloads) return ADMIN_GROUPS
  return ADMIN_GROUPS.map(g => ({ ...g, pages: [...g.pages.filter(p => !DOWNLOADS.includes(p.id) && p.id !== 'agent'), ...(g.id === 'server' ? [page('agent')] : [])] })).filter(g => g.pages.length)
}

/** Страница, которой принадлежит адрес: самая длинная из подходящих */
export function adminPageOf(path: string, groups = ADMIN_GROUPS) {
  let best: { group: AdminGroup, page: AdminGroup['pages'][number] } | null = null
  for (const group of groups) {
    for (const p of group.pages) {
      if ((path === p.to || (p.to !== '/admin' && path.startsWith(`${p.to}/`))) && p.to.length > (best?.page.to.length ?? 0)) best = { group, page: p }
    }
  }
  return best
}

/** Сколько ждёт на каждой странице: по ссылкам из «Требует внимания» */
export function waitingByPage(items: { link: string, count: number }[]): Record<string, number> {
  const out: Record<string, number> = {}
  for (const i of items) {
    const hit = adminPageOf(i.link.split(/[?#]/)[0]!)
    if (hit && hit.page.id !== 'overview') out[hit.page.id] = (out[hit.page.id] ?? 0) + Math.max(1, i.count)
  }
  return out
}

export type SettingTopic = 'general' | 'info' | 'playback' | 'downloads'
export type FieldKind = 'text' | 'long' | 'secret' | 'switch' | 'number' | 'choice' | 'date'
export type FieldValue = string | number | boolean | null
/** Подписи — `cfg.f.<id>.name|note|words`, где id — путь с подчёркиванием вместо точки */
export interface SettingDef {
  path: string
  topic: SettingTopic
  /** Заголовок внутри темы: `cfg.block.<block>` */
  block: string
  kind: FieldKind
  min?: number
  max?: number
  step?: number
  /** `cfg.unit.<unit>`: что стоит после числа */
  unit?: string
  /** Число в поле = значение / scale: миллисекунды показываем секундами */
  scale?: number
  options?: FieldValue[]
  /** Пустое число — «без предела» */
  empty?: boolean
}
const set = (topic: SettingTopic, block: string, path: string, kind: FieldKind, rest: Partial<SettingDef> = {}): SettingDef => ({ topic, block, path, kind, ...rest })

export const SETTINGS: SettingDef[] = [
  set('general', 'server', 'serverName', 'text'),
  set('general', 'server', 'branding.loginText', 'long'),
  set('general', 'server', 'branding.accentLogo', 'switch'),
  set('general', 'privacy', 'adminsSeeHistory', 'switch'),
  set('general', 'privacy', 'problemsToDevelopers', 'switch'),
  set('general', 'privacy', 'errorsToDevelopers', 'switch'),
  set('general', 'privacy', 'addressToDevelopers', 'switch'),
  set('general', 'rooms', 'chatWords', 'long'),
  set('general', 'rooms', 'gifKey', 'secret'),
  set('general', 'look', 'branding.css', 'long'),
  set('info', 'sources', 'tmdbKey', 'secret'),
  set('info', 'sources', 'metadataLang', 'choice', { options: ['ru', 'uk', 'en', 'de', 'fr', 'es', 'ja'] }),
  set('info', 'marks', 'markersEnabled', 'switch'),
  set('info', 'marks', 'storyboardsEnabled', 'switch'),
  set('info', 'marks', 'autoSubtitles', 'switch'),
  set('info', 'marks', 'trickplay.intervalMs', 'number', { min: 1, max: 60, scale: 1000, unit: 'sec' }),
  set('info', 'marks', 'trickplay.width', 'choice', { options: [240, 320, 480] }),
  set('playback', 'transcode', 'hwaccel', 'choice', { options: ['auto', 'software'] }),
  set('playback', 'transcode', 'maxTranscodes', 'number', { min: 1, max: 16 }),
  set('playback', 'transcode', 'playback.maxBitrate', 'number', { min: 1, max: 200, scale: 1_000_000, unit: 'mbit', empty: true }),
  set('playback', 'transcode', 'playback.throttle', 'switch'),
  set('playback', 'transcode', 'playback.hevcOutput', 'switch'),
  set('playback', 'quality', 'playback.preset', 'choice', { options: ['ultrafast', 'superfast', 'veryfast', 'faster', 'fast', 'medium', 'slow'] }),
  set('playback', 'quality', 'playback.crf', 'number', { min: 14, max: 32 }),
  set('playback', 'quality', 'playback.threads', 'number', { min: 0, max: 64 }),
  set('playback', 'quality', 'playback.toneMapping', 'choice', { options: ['auto', 'off'] }),
  set('playback', 'quality', 'playback.toneMappingAlgorithm', 'choice', { options: ['hable', 'mobius', 'reinhard', 'clip'] }),
  set('playback', 'quality', 'playback.stereoBoost', 'number', { min: 1, max: 3, step: 0.1 }),
  set('playback', 'resume', 'playback.resumeMinPct', 'number', { min: 0, max: 50, unit: 'pct' }),
  set('playback', 'resume', 'playback.resumeMaxPct', 'number', { min: 50, max: 100, unit: 'pct' }),
  set('playback', 'resume', 'playback.resumeMinMs', 'number', { min: 0, max: 120, scale: 60_000, unit: 'min' }),
  set('downloads', 'speed', 'downloadLimitBps', 'number', { min: 1, max: 1000, scale: 1_000_000, unit: 'mbs', empty: true }),
  set('downloads', 'speed', 'uploadLimitBps', 'number', { min: 1, max: 1000, scale: 1_000_000, unit: 'mbs', empty: true }),
  set('downloads', 'place', 'cacheLimitGb', 'number', { min: 1, max: 10_000, unit: 'gb' }),
  set('downloads', 'choice', 'lookInside', 'switch'),
]
export const settingId = (d: Pick<SettingDef, 'path'>) => d.path.replaceAll('.', '_')

/** Значение по пути: 'playback.crf'; undefined — сервер такой настройки не знает */
export function pick(o: object, path: string): FieldValue | undefined {
  return path.split('.').reduce<unknown>((v, k) => (v == null ? undefined : (v as Record<string, unknown>)[k]), o) as FieldValue | undefined
}
/** 'playback.crf', 20 → { playback: { crf: 20 } } */
export const nest = (path: string, value: unknown) => path.split('.').reduceRight<unknown>((v, k) => ({ [k]: v }), value) as Record<string, unknown>
