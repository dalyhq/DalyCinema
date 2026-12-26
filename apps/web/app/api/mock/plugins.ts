// Плагины для мока: сайты вымышленные, кроме Internet Archive
import type { FoundSubtitle, Indexer, Plugin, PluginAvailable, PluginCatalog, PluginLogLine, PluginOffer, PluginSetting, PluginTest, PluginValue, SubtitleTrack, Version } from '../types'
import { SIGNS } from './live'
import { ApiFailure } from '../client'

const flags = new URLSearchParams(location.search)
const pause = (ms: number) => new Promise(r => setTimeout(r, ms))
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const sum = (seed: number) => Array.from({ length: 64 }, (_, i) => ((seed * (i + 7) * 31 + i * i) % 16).toString(16)).join('')
const URL_A = 'https://plugins.example.org/catalog.json'

const clubSettings: PluginSetting[] = [
  { key: 'token', label: 'Ключ клуба', kind: 'secret', required: true, note: 'Выдают в профиле на сайте клуба.' },
  { key: 'team', label: 'Любимая команда переводчиков', kind: 'text', default: 'Любая', note: 'Её субтитры окажутся выше.' },
  { key: 'limit', label: 'Сколько вариантов показывать', kind: 'number', default: 20 },
  { key: 'format', label: 'Формат', kind: 'choice', options: [{ value: 'any', label: 'Любой' }, { value: 'srt', label: 'SRT' }, { value: 'ass', label: 'ASS с оформлением' }], default: 'any' },
  { key: 'sdh', label: 'Брать субтитры для глухих', kind: 'switch', default: false, note: 'С описанием звуков и музыки.' },
]
const base = (key: string, name: string, version: string, seed: number) => ({ key, name, version, sha256: sum(seed), hosts: [] as string[], settings: [] as PluginSetting[], values: {} as Record<string, PluginValue>, hasSecrets: [] as string[], enabled: true, home: false, viaAgent: false })
export const plugins: Plugin[] = flags.get('empty') || flags.get('plugins') === 'none' ? [] : [
  { ...base('archive', 'Internet Archive', '1.2.0', 3), id: 'p1', description: 'Ищет фильмы и передачи в общественном достоянии. Понимает год и оригинальное название.', author: 'DalyCinema', homepage: 'https://archive.org', provides: ['indexer'], hosts: ['archive.org', '*.archive.org'], settings: [{ key: 'collection', label: 'Коллекция', kind: 'text', note: 'Искать только в ней. Пусто — везде.' }], lastOkAt: ago(12) },
  { ...base('club-subs', 'Подписи киноклуба', '2.0.1', 5), id: 'p2', description: 'Субтитры, которые переводят участники клуба.', author: 'Киноклуб «Дубль»', homepage: 'https://subs.example.org', provides: ['subtitles'], hosts: ['subs.example.org'], settings: clubSettings, values: { limit: 30 }, hasSecrets: ['token'], update: '2.1.0', lastOkAt: ago(180) },
  { ...base('festival-shelves', 'Полки фестивалей, ретроспектив и редких показов короткого метра со всего мира', '0.9.14-beta.3', 9), id: 'p3', description: 'Каждую неделю собирает полки из программ фестивалей: призёры, ретроспективы, короткий метр. Пишет в киноклуб, когда вышла новая серия.', author: 'Архив любителей очень длинных названий и подробных описаний', provides: ['shelves', 'events'], hosts: ['festival.example.org', '*.a-very-long-subdomain-for-festival-programmes.example.org'], enabled: false, settings: [{ key: 'city', label: 'Город', kind: 'choice', required: true, options: [{ value: 'a', label: 'Приморск' }, { value: 'b', label: 'Верхние Сады' }] }], lastError: 'festival.example.org не ответил за 30 секунд' },
]
const catalogs: PluginCatalog[] = flags.get('empty') || flags.get('catalogs') === 'none' ? [] : [
  { id: 'c0', url: 'https://raw.example.org/dalycinema/plugins/catalog.json', name: 'DalyCinema', official: true },
  { id: 'c1', url: URL_A, name: 'Каталог киноклуба' },
  { id: 'c2', url: 'https://old.example.org/plugins.json', name: '', error: 'Каталог не отвечает: HTTP 503' },
]
const shop: Omit<PluginAvailable, 'installed'>[] = [
  { key: 'archive', name: 'Internet Archive', description: 'Ищет фильмы и передачи в общественном достоянии.', author: 'DalyCinema', version: '1.2.0', url: 'https://plugins.example.org/archive-1.2.0.wasm', sha256: sum(3), catalog: 'Каталог киноклуба' },
  { key: 'club-subs', name: 'Подписи киноклуба', description: 'Субтитры, которые переводят участники клуба.', author: 'Киноклуб «Дубль»', version: '2.1.0', url: 'https://plugins.example.org/club-subs-2.1.0.wasm', sha256: sum(6), catalog: 'Каталог киноклуба' },
  { key: 'weekend', name: 'Кино на выходные', description: 'Полка на главной: три фильма на вечер, каждую пятницу новые.', author: 'Ника', version: '1.0.0', url: 'https://plugins.example.org/weekend-1.0.0.wasm', sha256: sum(11), catalog: 'Каталог киноклуба' },
  { key: 'night-school', name: 'Ночная школа документального кино: лекции, разборы и открытые показы', description: 'Ищет записи лекций и открытых показов на сайте школы. Нужен логин слушателя, его можно получить бесплатно.', author: 'Ночная школа', version: '3.4.2', url: 'https://plugins.example.org/night-school-3.4.2.wasm', sha256: sum(13), catalog: 'Каталог киноклуба' },
]
const updates: Record<string, Partial<PluginOffer>> = {
  'club-subs': { hosts: ['subs.example.org', 'cdn.example.org', '*.mirror.example.org'], newHosts: ['cdn.example.org', '*.mirror.example.org'], provides: ['subtitles'], settings: clubSettings, homepage: 'https://subs.example.org' },
  'weekend': { hosts: [], provides: ['shelves'] },
  'night-school': { hosts: ['school.example.org'], provides: ['indexer'], settings: [{ key: 'user', label: 'Логин слушателя', kind: 'text', required: true }, { key: 'pass', label: 'Пароль', kind: 'secret', required: true }, { key: 'cookie', label: 'Cookie из браузера', kind: 'secret' }] },
}
let offered: PluginOffer | null = null
function inspect(url?: string, extra: Omit<PluginAvailable, 'installed'>[] = []): PluginOffer {
  if (url?.includes('broken')) throw new ApiFailure(400, 'plugin', 'Это не плагин DalyCinema: в файле нет описания')
  const s = [...extra, ...shop].find(x => x.url === url) ?? { ...shop[2]!, key: 'own', name: 'Свой плагин', description: 'Собран из файла на этом компьютере.', author: 'Вы', version: '0.1.0', sha256: sum(21) }
  const old = plugins.find(p => p.key === s.key)
  const more = updates[s.key] ?? (s.provides ? { provides: s.provides, hosts: s.hosts } : null) ?? (old ? { hosts: old.hosts, provides: old.provides, settings: old.settings } : {})
  return offered = { token: 't1', key: s.key, name: s.name, version: s.version, description: s.description, author: s.author, sha256: s.sha256, icon: s.icon, access: s.access, sizeBytes: s.sizeBytes, updatedAt: s.updatedAt, links: s.links, provides: ['shelves'], hosts: ['own.example.org'], settings: [], ...more, replaces: old?.version, newHosts: old ? more.newHosts ?? [] : more.hosts ?? ['own.example.org'] }
}
function install(): Plugin {
  const { token: _, replaces, newHosts: __, ...about } = offered!
  const old = plugins.find(p => p.key === about.key)
  if (replaces && old) return Object.assign(old, about, { update: null })
  const made: Plugin = { ...about, id: `p${Date.now()}`, values: {}, hasSecrets: [], enabled: false, home: false, viaAgent: false }
  plugins.push(made)
  return made
}

// ─── Источники из плагинов ───
const sources = new Map<string, Indexer>()
export const pluginSources = () => plugins.filter(p => p.enabled && p.provides.includes('indexer')).map((p) => {
  const known = sources.get(p.id) ?? { id: `src-${p.id}`, name: p.name, kind: 'plugin', icon: p.icon, pluginId: p.id, url: '', config: null, hasKey: false, hasCookie: false, enabled: true, lastOkAt: p.lastOkAt, priority: 12, stats: { searches: 58, failures: 1, avgMs: 1200, taken: 6 } }
  sources.set(p.id, known)
  return known
})
export const pluginSource = (id: string) => pluginSources().find(s => s.id === id)!
/** Логин и пароль сервер назад не отдаёт — только то, что они есть */
export function withLogin({ username, password, ...rest }: Partial<Indexer>): Partial<Indexer> {
  return { ...rest, ...(username !== undefined && { hasLogin: !!username && password !== '' }) }
}

const names: Record<string, FoundSubtitle[]> = {
  ru: [
    { icon: SIGNS.subs, pluginId: 'p2', plugin: 'Подписи киноклуба', id: 'a', name: 'Saito-eki no Yoru S02E07 [Дубль] полный перевод', lang: 'ru', note: 'SRT, скачали 412 раз' },
    { pluginId: 'p2', plugin: 'Подписи киноклуба', id: 'b', name: 'Saito-eki.no.Yoru.S02E07.1080p.BluRay.x265.10bit.FLAC.2.0-KawaSubs.with.styled.signs.and.karaoke.ru', lang: 'ru', note: 'ASS с оформлением' },
  ],
  en: [{ pluginId: 'p2', plugin: 'Подписи киноклуба', id: 'c', name: 'Saito Station Nights 2x07', lang: 'en', note: 'SRT' }],
}
const test = (p: Plugin): PluginTest => (p.lastError ? { ok: false, error: p.lastError } : {
  ok: true,
  items: p.provides.includes('indexer') ? [{ title: 'Ночной поезд (1958) 720p', note: '1,4 ГБ · раздают 12' }, { title: 'Night.Train.1958.Restored.Edition.With.A.Very.Long.Release.Name.1080p.WEB-DL.AAC2.0.H.264', note: '4,2 ГБ · раздают 3' }]
    : p.provides.includes('subtitles') ? names.ru!.map(f => ({ title: f.name, note: f.note })) : p.provides.includes('shelves') ? [{ title: 'Кино на выходные', note: 'Тайтлов: 3' }] : null,
})
const log = (): PluginLogLine[] => [
  { at: ago(190), level: 'info', text: 'Плагин запущен' },
  { at: ago(40), level: 'warn', text: 'Ответ пришёл в windows-1251, перекодирован' },
  { at: ago(12), level: 'error', text: 'GET https://subs.example.org/search?q=%D1%81%D1%82%D0%B0%D0%BD%D1%86%D0%B8%D1%8F&page=1&lang=ru → HTTP 503' },
  { at: ago(11), level: 'info', text: 'Найдено: 2' },
]

type Body = Record<string, never>
/** Чем каталог дополняет вторая часть мока */
interface More { builtin: Omit<PluginAvailable, 'installed'>[], withIcon: (p: Omit<PluginAvailable, 'installed'>) => Omit<PluginAvailable, 'installed'> }
export const pluginRoutes = (versions: Version[], { builtin, withIcon }: More): [string, RegExp, (m: string[], q: URLSearchParams, b: Body) => unknown][] => [
  ['GET', /^\/admin\/plugins$/, () => plugins],
  ['POST', /^\/admin\/plugins\/inspect$/, async (_, __, b) => { await pause(700); return inspect((b as { url?: string }).url, [...builtin, ...shop.map(withIcon)]) }],
  ['POST', /^\/admin\/plugins$/, async () => { await pause(500); return install() }],
  ['GET', /^\/admin\/plugins\/catalogs$/, () => catalogs],
  ['POST', /^\/admin\/plugins\/catalogs$/, (_, __, b) => {
    const { url } = b as unknown as { url: string }
    if (!/^https:/.test(url)) throw new ApiFailure(400, 'url', 'Каталог нужен по https')
    const c = { id: `c${Date.now()}`, url, name: catalogs.length ? 'Новый каталог' : 'Каталог киноклуба' }
    catalogs.push(c)
    return c
  }],
  ['DELETE', /^\/admin\/plugins\/catalogs\/(.+)$/, (m) => { catalogs.splice(catalogs.findIndex(c => c.id === m[1]), 1) }],
  ['GET', /^\/admin\/plugins\/available$/, () => [...builtin, ...(catalogs.some(c => !c.error) ? shop.map(withIcon) : [])].map(s => ({ ...s, installed: plugins.find(p => p.key === s.key)?.version }))],
  ['POST', /^\/admin\/plugins\/(.+)\/test$/, async (m) => { await pause(700); const p = plugins.find(x => x.id === m[1])!; const r = test(p); if (r.ok) p.lastOkAt = ago(0); return r }],
  ['GET', /^\/admin\/plugins\/(.+)\/log$/, m => (plugins.find(p => p.id === m[1])?.lastOkAt ? log() : [])],
  ['PATCH', /^\/admin\/plugins\/(.+)$/, (m, _, b) => {
    const p = plugins.find(x => x.id === m[1])!
    const { values, ...rest } = b as unknown as { values?: Record<string, PluginValue> }
    Object.assign(p, rest)
    for (const [k, v] of Object.entries(values ?? {})) {
      const secret = p.settings.find(s => s.key === k)?.kind === 'secret'
      if (secret) p.hasSecrets = [...p.hasSecrets.filter(x => x !== k), ...(v === '' ? [] : [k])]
      else if (v === '') Reflect.deleteProperty(p.values, k)
      else p.values[k] = v
    }
    return p
  }],
  ['DELETE', /^\/admin\/plugins\/(.+)$/, (m) => { plugins.splice(plugins.findIndex(p => p.id === m[1]), 1) }],
  ['GET', /^\/versions\/([^/]+)\/subtitles\/find$/, async (_, q) => { await pause(700); return names[q.get('lang') ?? ''] ?? [] }],
  ['POST', /^\/versions\/([^/]+)\/subtitles\/take$/, async (m, _, b) => {
    await pause(500)
    const f = Object.values(names).flat().find(x => x.id === b.id)!
    const s: SubtitleTrack = { id: `s${Date.now()}`, lang: f.lang, langName: f.lang === 'ru' ? 'Русский' : 'English', title: f.name, format: 'srt', forced: false, sdh: false, external: true, default: false, uploaded: true, offsetMs: 0 }
    versions.find(v => v.id === m[1])!.subtitles.push(s)
    return s
  }],
]
