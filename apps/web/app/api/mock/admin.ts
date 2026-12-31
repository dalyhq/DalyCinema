// Мок управления: люди, приглашения, обзор, расписание, журналы, ключи, копия.
// `?admin=quiet` — ничего не ждёт, `fresh` — первые шаги, `old` — сервер ещё не знает новых адресов,
// `?me=blocked|expired` — вход закрыт, `?history=off` — администраторы историю не видят
import type { AdminHit, ApiKey, Attention, AuditRow, BackupState, Flow, FlowDetails, FlowLine, FlowTrouble, HistoryRow, Invite, Library, LibraryOptions, Limits, LogLine, NowPlaying, Overview, PersonDetails, PersonPatch, PersonRow, PersonStatus, Preset, Provider, Role, ScheduleRow, ServerSettings, TitleCard } from '../types'
import { ApiFailure } from '../client'
import { plugins } from './plugins'
import { SIGN } from './signs'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Body = any
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: Body) => unknown]
interface Ctx { cards: TitleCard[], libraries: Library[], meId: string }

const flags = new URLSearchParams(location.search)
const mode = flags.get('admin')
const MIN = 60_000
const HOUR = 60 * MIN
const DAY = 24 * HOUR
const at = (ms: number) => new Date(Date.now() + ms).toISOString()
const day = (n: number) => at(-n * DAY).slice(0, 10)
/** Предсказуемый «случай»: снимки не скачут */
const rnd = (i: number) => { const x = Math.sin(i * 12.9898) * 43758.5453; return x - Math.floor(x) }
const fail = (status: number, code: string, message: string, field?: string): never => { throw new ApiFailure(status, code, message, field) }
const gone = () => fail(404, 'not_found', 'Не нашли')

const free: Limits = { streams: null, height: null, transcode: true, requestsPerWeek: null, autoApprove: false, downloadsGb: null, download: false }
const presets: Preset[] = [
  { id: 'p1', name: 'Друг', roles: ['viewer', 'finder'], libraryIds: null, maxAge: null, limits: { ...free }, builtin: true },
  { id: 'p4', name: 'Помощник', roles: ['viewer', 'downloader', 'approver'], libraryIds: null, maxAge: null, limits: { ...free }, builtin: true },
  { id: 'p2', name: 'Зритель', roles: ['viewer'], libraryIds: null, maxAge: null, limits: { ...free, streams: 1, height: 1080, requestsPerWeek: 3 }, builtin: true },
  { id: 'p3', name: 'Детский', roles: ['viewer'], libraryIds: null, maxAge: 12, limits: { ...free, streams: 1, requestsPerWeek: 3 }, builtin: true },
]
const invites: Invite[] = [
  { id: 'i1', name: 'Для соседей', roles: ['viewer'], libraryIds: ['l1', 'l2'], maxAge: null, limits: presets[2]!.limits, accessDays: 30, uses: 3, used: 1, expiresAt: at(5 * DAY), createdAt: at(-2 * DAY), createdBy: 'Мира', people: [{ id: 'u7', name: 'Глеб' }] },
  { id: 'i2', name: null, roles: ['viewer', 'finder'], libraryIds: null, maxAge: null, limits: presets[0]!.limits, accessDays: null, uses: 1, used: 0, expiresAt: at(20 * HOUR), createdAt: at(-4 * HOUR), createdBy: 'Мира', people: [] },
]

const row = (id: string, name: string, o: Partial<PersonRow>): PersonRow => ({ id, name, email: `${id}@example.org`, avatarUrl: null, roles: ['viewer'], idpAdmin: false, lastSeenAt: at(-2 * HOUR), createdAt: at(-60 * DAY), libraryIds: null, maxAge: null, status: 'active', accessUntil: null, limits: { ...free }, note: null, invitedBy: null, devices: 2, nowPlaying: null, watchedMs30: 14 * HOUR, ...o })
const people: PersonRow[] = [
  row('u1', 'Мира', { email: 'mira@example.org', roles: ['viewer', 'downloader', 'admin'], idpAdmin: true, lastSeenAt: at(0), devices: 4, watchedMs30: 31 * HOUR, createdAt: at(-400 * DAY) }),
  row('u2', 'Лев', { email: 'lev@example.org', roles: [], status: 'waiting', lastSeenAt: at(-12 * MIN), createdAt: at(-12 * MIN), devices: 1, watchedMs30: 0 }),
  row('u9', 'Александра Константинопольская', { email: 'alexandra.konstantinopolskaya@example.org', roles: [], status: 'waiting', lastSeenAt: at(-5 * HOUR), createdAt: at(-5 * HOUR), devices: 1, watchedMs30: 0 }),
  row('u3', 'Ника', { email: null, roles: ['viewer', 'downloader'], lastSeenAt: at(-1 * MIN), nowPlaying: 'Ночной город', devices: 3, watchedMs30: 46 * HOUR, limits: { ...free, streams: 2 } }),
  row('u4', 'Тая', { email: 'taya@example.org', libraryIds: ['l1', 'l3'], maxAge: 12, lastSeenAt: at(-20 * HOUR), note: 'Дочь Ники', limits: { ...presets[2]!.limits }, watchedMs30: 22 * HOUR }),
  row('u5', 'Роман', { email: 'roman@example.org', lastSeenAt: at(-3 * DAY), watchedMs30: 5 * HOUR, limits: { ...presets[1]!.limits } }),
  row('u6', 'Агата', { email: 'agata@example.org', lastSeenAt: at(-2 * MIN), nowPlaying: 'Каньон', watchedMs30: 19 * HOUR }),
  row('u7', 'Глеб', { email: 'gleb@example.org', lastSeenAt: at(-9 * HOUR), invitedBy: 'Мира', libraryIds: ['l1', 'l2'], accessUntil: at(24 * DAY), limits: { ...presets[1]!.limits }, watchedMs30: 3 * HOUR, devices: 1 }),
  row('u8', 'Ян', { email: 'yan@example.org', status: 'blocked', lastSeenAt: at(-40 * DAY), watchedMs30: 0, note: 'Раздал свой вход друзьям' }),
  row('u10', 'Вера', { email: 'vera@example.org', status: 'expired', accessUntil: at(-3 * DAY), lastSeenAt: at(-4 * DAY), invitedBy: 'Мира', watchedMs30: 90 * MIN, devices: 1 }),
]
if (mode === 'quiet' || mode === 'fresh') people.splice(1, 2)
if (mode === 'fresh') people.splice(1)

const statusOf = (p: PersonRow): PersonStatus => (p.status === 'blocked' ? 'blocked' : !p.roles.length ? 'waiting' : p.accessUntil && Date.parse(p.accessUntil) < Date.now() ? 'expired' : 'active')
const me1 = { id: 'u1', name: 'Мира' }
const act = (id: string, ago: number, by: AuditRow['by'], kind: string, target: string | null, text: string, changes: AuditRow['changes'] = []): AuditRow => ({ id, at: at(-ago), by, kind, target, text, changes })
const audit: AuditRow[] = [
  act('a1', 35 * MIN, me1, 'settings.edit', null, 'Изменены настройки сервера', [{ field: 'maxTranscodes', from: 1, to: 2 }, { field: 'playback.crf', from: 23, to: 21 }, { field: 'tmdbKey', from: null, to: 'изменён' }]),
  act('a6', 2 * HOUR, me1, 'person.edit', 'Тимофей', 'Изменён доступ: Тимофей', [{ field: 'roles', from: ['viewer'], to: ['viewer', 'downloader'] }, { field: 'libraries', from: null, to: ['Фильмы', 'Сериалы'] }, { field: 'limits.streams', from: 1, to: 2 }, { field: 'accessUntil', from: null, to: at(30 * DAY) }]),
  act('a2', 2 * DAY, me1, 'invite.add', 'Для соседей', 'Создано приглашение «Для соседей»'),
  act('a3', 3 * DAY, { id: null, name: 'Вера' }, 'invite.used', 'Для соседей', 'Вход по приглашению «Для соседей»'),
  act('a4', 9 * DAY, me1, 'plugin.edit', 'Internet Archive', 'Изменён плагин «Internet Archive» · ключ «Панель на кухне»', [{ field: 'version', from: '1.1.0', to: '1.2.0' }]),
  act('a5', 40 * DAY, me1, 'person.block', 'Ян', 'Закрыт доступ: Ян', [{ field: 'blocked', from: false, to: true }]),
  ...Array.from({ length: 24 }, (_, i) => (i % 3 ? act(`b${i}`, (41 + i * 4) * DAY, me1, 'library.edit', 'Аниме', 'Изменена медиатека «Аниме»', [{ field: 'options.refreshDays', from: null, to: 30 }]) : act(`b${i}`, (41 + i * 4) * DAY, me1, 'source.edit', 'Internet Archive', 'Изменён источник «Internet Archive»', [{ field: 'enabled', from: false, to: true }]))),
]
const flow = (id: string, who: string, name: string, title: string, device: string, ago: number, long: number, smooth: number, trouble: Flow['trouble'], way: Partial<Flow['way']> = {}): Flow => ({ id, userId: who, userName: name, title: flags.get('history') === 'off' && who !== 'u1' ? null : title, episode: null, platform: 'web', device, smooth, trouble, startedAt: at(-ago - long), lastAt: at(-ago),
  way: { video: 'copy', audio: 'transcode', why: null, width: 1920, height: 804, toHeight: null, fps: 23.976, bitrate: 11_600_000, hdr: null, torrent: false, ...way },
  about: { ua: 'Mozilla/5.0', engine: 'hls.js', screen: '1920×1080 @1', cores: 8, gpu: 'Видеокарта (Direct3D11)', hardware: true, smooth: true } })
const flows: Flow[] = [
  flow('w1', 'u3', 'Ника', 'Ночной город', 'Chrome, Windows', 0, 48 * MIN, 190, { screen: 98 }),
  flow('w2', 'u6', 'Агата', 'Каньон', 'Safari, iPhone', 2 * MIN, 95 * MIN, 560, { net: 12, source: 4 }, { torrent: true, audio: 'copy' }),
  flow('w3', 'u1', 'Мира', 'Тихая вода', 'Firefox, Mac', 5 * HOUR, 110 * MIN, 655, {}),
]
const flowLines = (f: Flow): FlowLine[] => [...Array.from({ length: 40 }, (_, i): FlowLine => {
  const kinds = Object.keys(f.trouble) as FlowTrouble[]
  const trouble = kinds.length && i % 9 < 4 ? kinds[Math.floor(i / 9) % kinds.length]! : null
  const wait = trouble === 'net' || trouble === 'source'
  const played = wait ? 6400 : 10_000
  const n = Math.round(played * 0.024)
  return { at: at(-i * 10_000 + Date.parse(f.lastAt) - Date.now()), positionMs: 48 * MIN - i * 10_000, trouble, torrent: f.way.torrent ? { downBps: trouble === 'source' ? 310_000 : 5_200_000, peers: 14 } : null,
    health: { ms: 10_000, playedMs: played, frames: n, dropped: 0, shown: trouble === 'screen' ? 28 + Math.round(rnd(i) * 9) : n - 1, screenHz: 60, freezeMs: 12, aheadMs: wait ? 400 : 28_000 + rnd(i) * 9000, stalls: wait ? 1 : 0, stallMs: wait ? 3600 : 0, seeks: i === 20 ? 1 : 0, netBps: trouble === 'net' ? 4_100_000 : 62_000_000, rate: 1, driftMs: null, hidden: false, error: null },
    served: { parts: 3, bytes: 14_000_000, waitMs: trouble === 'source' ? 6200 : 60, failed: 0 } }
}), { at: f.startedAt, positionMs: 0, note: 'slowPart', part: 'v/0.m4s', ms: 4100 }]
const wrote = (kind: string, target: string | null, text: string, changes: AuditRow['changes'] = []) => { audit.unshift({ id: `n${audit.length}`, at: at(0), by: me1, kind, target, text, changes }) }

function patchPerson(id: string, body: PersonPatch, meId: string): PersonRow {
  const p = people.find(x => x.id === id) ?? gone()
  if (body.blocked && id === meId) fail(409, 'self', 'Закрыть вход самому себе нельзя')
  if (body.roles && !body.roles.includes('admin') && p.roles.includes('admin')) {
    if (p.idpAdmin) fail(409, 'idp_admin', 'Эту роль выдал сервис входа: снять её можно только там')
    if (people.filter(x => x.roles.includes('admin')).length < 2) fail(409, 'last_admin', 'Это последний администратор')
  }
  const { presetId, blocked, limits, ...rest } = body
  const preset = presets.find(x => x.id === presetId)
  const before: Record<string, unknown> = { ...p }
  if (preset) Object.assign(p, { roles: [...preset.roles], libraryIds: preset.libraryIds, maxAge: preset.maxAge, limits: { ...preset.limits } })
  if (blocked != null) p.status = blocked ? 'blocked' : 'active'
  if (limits) p.limits = { ...p.limits, ...limits }
  Object.assign(p, rest)
  p.status = statusOf(p)
  wrote('person.edit', p.name, `Изменён доступ: ${p.name}`, Object.keys(rest).map(k => ({ field: k, from: before[k], to: (p as unknown as Record<string, unknown>)[k] })))
  return p
}

const levels: LogLine['level'][] = ['info', 'info', 'debug', 'info', 'warn', 'info', 'info', 'error']
const lines = ['Сканируем /media/series', 'GET /api/home 200 за 42 мс', 'Кеш картинок: попадание', 'Задача «Кадры для перемотки» готова за 18 с', 'Источник «Второй каталог» отвечает дольше 5 с', 'Просмотр начат: Каньон, 2×04', 'Описание обновлено: «Глубокий сигнал»', 'ffmpeg вышел с кодом 1: Invalid data found when processing input\n  файл: /media/movies/old/film_final_2.avi']
const logs: LogLine[] = Array.from({ length: 260 }, (_, i) => ({ at: at(-i * 47_000 - 1000), level: levels[i % 8]!, target: ['library', 'http', 'images', 'jobs', 'sources', 'playback', 'metadata', 'media'][i % 8]!, text: lines[i % 8]! }))
let logTick = 0

const schedule: ScheduleRow[] = [
  { key: 'scan', name: 'Проверка медиатек', note: 'Ищет новые и пропавшие файлы', everyMs: 6 * HOUR, lastAt: at(-2 * HOUR), lastMs: 64_000, lastError: null, nextAt: at(4 * HOUR), running: false },
  { key: 'metadata', name: 'Обновление описаний', note: 'Свежие серии, оценки и постеры', everyMs: DAY, lastAt: at(-9 * HOUR), lastMs: 312_000, lastError: null, nextAt: at(15 * HOUR), running: false },
  { key: 'follow', name: 'Поиск для слежения', note: 'Новые серии того, за чем следите', everyMs: 15 * MIN, lastAt: at(-4 * MIN), lastMs: 8200, lastError: null, nextAt: at(11 * MIN), running: true },
  { key: 'backup', name: 'Резервная копия', note: 'База и настройки', everyMs: DAY, lastAt: at(-30 * HOUR), lastMs: 9400, lastError: 'На диске /backup нет места', nextAt: at(1 * HOUR), running: false },
  { key: 'plugins', name: 'Обновление плагинов', note: null, everyMs: 12 * HOUR, lastAt: null, lastMs: null, lastError: null, nextAt: at(3 * HOUR), running: false },
  { key: 'plugin:watch-diary:week', name: 'Итоги недели', note: 'Плагин «Дневник кинозала»', everyMs: 7 * DAY, lastAt: at(-400 * MIN), lastMs: 80, lastError: null, nextAt: at(6 * DAY), running: false, icon: SIGN.diary, pluginId: 'pl2' },
]
const keys: ApiKey[] = [{ id: 'k1', name: 'Панель на кухне', scopes: ['read'], createdAt: at(-60 * DAY), lastUsedAt: at(-3 * MIN) }]
let backup: BackupState = mode === 'fresh' ? { at: null, sizeBytes: null, state: 'none', error: null } : { at: at(-7 * HOUR), sizeBytes: 84e6, state: 'ok', error: null }
const providers: Provider[] = [
  { id: 'tmdb', name: 'TMDB', kinds: ['info', 'images'], ready: true },
  { id: 'anilist', name: 'AniList', kinds: ['info', 'images'], ready: true },
  { id: 'tvmaze', name: 'TVmaze', kinds: ['info'], ready: true },
  { id: 'plugin:kinoteka', name: 'Кинотека', kinds: ['info', 'images'], pluginId: 'pl1', ready: true, icon: SIGN.info },
]
const options = (l: Library): LibraryOptions => ({ metadataLang: null, imageLang: null, country: null, providers: l.kind === 'anime' ? ['anilist', 'tmdb'] : ['tmdb', 'tvmaze'], imageProviders: ['tmdb'], readNfo: true, writeNfo: false, watch: true, refreshDays: 30, subtitleLangs: ['ru'], chapterImages: false, hideFromHome: false })
/** То, чем настройки дополняет новый сервер */
export const moreSettings: Partial<ServerSettings> = {
  adminsSeeHistory: flags.get('history') !== 'off',
  problemsToDevelopers: true,
  errorsToDevelopers: false,
  addressToDevelopers: false,
  chatWords: 'дурак\nдрянь',
  playback: { resumeMinPct: 5, resumeMaxPct: 90, resumeMinMs: 5 * MIN, maxBitrate: null, throttle: true, preset: 'veryfast', crf: 21, threads: 0, toneMapping: 'auto', toneMappingAlgorithm: 'hable', hevcOutput: false, stereoBoost: 1.2 },
  branding: { loginText: 'Домашний кинотеатр. Ключи под ковриком.', css: null, accentLogo: false },
  trickplay: { intervalMs: 10_000, width: 320 },
}

export function adminRoutes({ cards, libraries, meId }: Ctx): Route[] {
  for (const l of libraries) { l.paths = l.id === 'l2' ? [l.path, '/media/docs'] : [l.path]; l.options = options(l) }
  const T = (id: string) => cards.find(c => c.id === id) ?? cards[0]!
  const play = (id: string, uid: string, title: TitleCard, o: Partial<NowPlaying>): NowPlaying => ({ id, user: { id: uid, name: people.find(p => p.id === uid)?.name ?? 'Мира', avatarUrl: null }, titleId: title.id, title: title.title, episode: null, posterUrl: title.poster ?? null, platform: 'web', device: 'Chrome, Mac', positionMs: 12 * MIN, durationMs: 48 * MIN, paused: false, video: 'direct', audio: 'direct', why: null, height: 1080, bitrate: 8e6, ...o })
  const playing: NowPlaying[] = mode === 'quiet' || mode === 'fresh'
    ? []
    : [
        play('s1', 'u3', T('night-city'), { episode: '3×02', platform: 'tvos', device: 'Гостиная', video: 'transcode', audio: 'transcode', why: 'телевизор не умеет AV1', height: 2160, bitrate: 24e6 }),
        play('s2', 'u6', T('canyon'), { episode: '2×04', platform: 'ios', device: 'iPhone', positionMs: 31 * MIN, paused: true }),
      ]
  const details = (p: PersonRow): PersonDetails => {
    const n = Number(p.id.slice(1))
    const quiet = !p.watchedMs30
    const own = cards.slice(n % 5, (n % 5) + 9)
    const history: HistoryRow[] = quiet ? [] : own.map((c, i) => ({ titleId: c.id, title: c.title, episode: c.kind === 'series' ? `${1 + (i % 3)}×0${1 + (i % 8)}` : null, platform: ['web', 'tvos', 'ios'][i % 3]!, startedAt: at(-(i * 21 + 2) * HOUR), watchedMs: (20 + i * 7) * MIN, completed: i % 3 !== 1 }))
    return {
      ...p,
      sessions: Array.from({ length: p.devices }, (_, i) => ({ id: `${p.id}d${i}`, name: ['Chrome, Mac', 'Гостиная', 'iPhone', 'Планшет'][i]!, platform: ['web', 'tvos', 'ios', 'web'][i]!, createdAt: at(-(50 - i) * DAY), lastSeenAt: at(-i * 30 * HOUR), current: p.id === meId && !i })),
      playing: playing.filter(x => x.user.id === p.id),
      stats: { totalMs: p.watchedMs30 * 5, titles: quiet ? 0 : 12 + n * 3, days: Array.from({ length: 30 }, (_, i) => ({ date: day(29 - i), ms: quiet || rnd(i + n) < 0.35 ? 0 : Math.round((rnd(i * 3 + n) * p.watchedMs30) / 10) })), topGenres: quiet ? [] : [{ name: 'Драма', share: 0.42 }, { name: 'Детектив', share: 0.27 }, { name: 'Фантастика', share: 0.18 }] },
      requests: { pending: n % 3, approved: quiet ? 0 : 6, declined: quiet ? 0 : 1 },
      downloads: { count: quiet ? 0 : 4, bytes: quiet ? 0 : 38e9 },
      history: moreSettings.adminsSeeHistory ? history : null,
    }
  }
  const attention = (): Attention[] => {
    if (mode === 'quiet' || mode === 'fresh') return []
    const waiting = people.filter(p => p.status === 'waiting').length
    return ([
      { key: 'space', level: 'error', kind: 'space', count: 1, text: 'На диске /backup кончилось место', link: '/admin/system' },
      { key: 'people', level: 'warn', kind: 'people', count: waiting, text: `Ждут доступа: ${waiting}`, link: '/admin/people?status=waiting' },
      { key: 'reports', level: 'warn', kind: 'reports', count: 1, text: 'Жалоб без ответа: 1', link: '/admin/reports' },
      { key: 'requests', level: 'info', kind: 'requests', count: flags.get('parts') === 'off' ? 0 : 3, text: 'Новые заявки: 3', link: '/requests' },
      { key: 'files', level: 'info', kind: 'files', count: 3, text: 'Файлы, которые не узнали: 3', link: '/admin/files' },
      { key: 'sources', level: 'warn', kind: 'sources', count: flags.get('parts') === 'off' ? 0 : 1, text: 'Источник «Второй каталог» не отвечает со вчерашнего дня', link: '/admin/sources' },
      { key: 'plugin:club-subs', level: 'info', kind: 'plugins', count: 1, text: '«Подписи киноклуба»: есть версия 2.1.0', link: '/admin/plugins/p2', icon: SIGN.subs },
      { key: 'jobs', level: 'warn', kind: 'jobs', count: 2, text: 'Не получилось задач: 2', link: '/admin/jobs' },
    ] satisfies Attention[]).filter(a => a.count)
  }
  const invite = (b: Body): Invite => ({ id: `i${invites.length + 1}`, name: b.name || null, roles: b.roles, libraryIds: b.libraryIds, maxAge: b.maxAge, limits: b.limits ?? { ...free }, accessDays: b.accessDays, uses: b.uses, used: 0, expiresAt: b.expiresInDays ? at(b.expiresInDays * DAY) : null, createdAt: at(0), createdBy: 'Мира', people: [] })

  const routes: Route[] = [
    ['GET', /^\/admin\/overview$/, (): Overview => ({
      attention: attention(),
      playing: playing.map(p => ({ ...p, positionMs: p.paused ? p.positionMs : Math.min(p.durationMs, p.positionMs + (performance.now() | 0)) })),
      activity: Array.from({ length: 14 }, (_, i) => ({ date: day(13 - i), ms: mode === 'fresh' ? 0 : Math.round((0.2 + rnd(i + 3)) * 9 * HOUR), people: mode === 'fresh' ? 0 : 1 + Math.floor(rnd(i) * 5) })),
      storage: [{ path: '/media', totalBytes: 8e12, freeBytes: 1.7e12 }, { path: '/data', totalBytes: 5e11, freeBytes: 3.1e11 }, ...(mode ? [] : [{ path: '/backup', totalBytes: 1e11, freeBytes: 2e8 }])],
      counts: mode === 'fresh' ? { movies: 0, series: 0, episodes: 0, people: 1, waiting: 0 } : { movies: 212, series: 111, episodes: 2840, people: people.length, waiting: people.filter(p => p.status === 'waiting').length },
      recent: mode === 'fresh' ? [] : cards.slice(4, 12).map((c, i) => ({ titleId: c.id, title: c.title, posterUrl: c.poster ?? null, addedAt: at(-i * 9 * HOUR) })),
      setup: mode === 'fresh' && !moreSettings.setupHidden ? [{ key: 'library', done: false, optional: false }, { key: 'tmdb', done: true, optional: false }, { key: 'source', done: false, optional: true }, { key: 'people', done: false, optional: true }] : null,
    })],
    ['DELETE', /^\/admin\/playing\/(.+)$/, (m) => { playing.splice(playing.findIndex(p => p.id === m[1]), 1) }],
    ['POST', /^\/admin\/playing\/(.+)\/message$/, () => undefined],

    ['GET', /^\/admin\/users$/, (_, q) => {
      const s = (q.get('q') ?? '').toLowerCase()
      const sort = q.get('sort') ?? 'name'
      const items = people.filter(p => (!s || `${p.name} ${p.email}`.toLowerCase().includes(s)) && (!q.get('status') || p.status === q.get('status')) && (!q.get('role') || p.roles.includes(q.get('role') as Role)))
      items.sort((a, b) => (sort === 'watched' ? b.watchedMs30 - a.watchedMs30 : sort === 'seen' ? Date.parse(b.lastSeenAt!) - Date.parse(a.lastSeenAt!) : a.name.localeCompare(b.name)))
      const count = (x: PersonStatus) => people.filter(p => p.status === x).length
      return { items, counts: { active: count('active'), waiting: count('waiting'), blocked: count('blocked'), expired: count('expired') } }
    }],
    ['POST', /^\/admin\/users\/bulk$/, (_, __, b) => {
      const skipped: { id: string, reason: string }[] = []
      let done = 0
      for (const id of b.ids) { try { patchPerson(id, b.patch, meId); done++ } catch (e) { skipped.push({ id, reason: (e as Error).message }) } }
      return { done, skipped }
    }],
    ['GET', /^\/admin\/users\/([^/]+)\/visible$/, (m, q) => { const p = people.find(x => x.id === m[1]) ?? gone(); const s = (q.get('q') ?? '').toLowerCase(); return cards.filter(c => (p.maxAge == null || Number.parseInt(c.ageRating ?? '0') <= p.maxAge) && (!s || c.title.toLowerCase().includes(s))).slice(0, 60) }],
    ['DELETE', /^\/admin\/users\/([^/]+)\/sessions(?:\/(.+))?$/, (m) => { const p = people.find(x => x.id === m[1])!; p.devices = m[2] ? p.devices - 1 : 0 }],
    ['GET', /^\/admin\/users\/([^/]+)$/, m => details(people.find(x => x.id === m[1]) ?? gone())],
    ['PATCH', /^\/admin\/users\/([^/]+)$/, (m, _, b) => patchPerson(m[1]!, b, meId)],
    ['PUT', /^\/admin\/users\/([^/]+)\/roles$/, (m, _, b) => patchPerson(m[1]!, b, meId)],
    ['DELETE', /^\/admin\/users\/([^/]+)$/, (m) => { people.splice(people.findIndex(x => x.id === m[1]), 1) }],

    ['GET', /^\/admin\/presets$/, () => presets],
    ['POST', /^\/admin\/presets$/, (_, __, b) => { const p = { ...b, id: `p${Date.now()}`, builtin: false }; presets.push(p); return p }],
    ['PATCH', /^\/admin\/presets\/(.+)$/, (m, _, b) => Object.assign(presets.find(p => p.id === m[1])!, b)],
    ['DELETE', /^\/admin\/presets\/(.+)$/, (m) => { presets.splice(presets.findIndex(p => p.id === m[1]), 1) }],
    ['GET', /^\/admin\/invites$/, () => invites],
    ['POST', /^\/admin\/invites$/, (_, __, b) => { const i = invite(b); invites.unshift(i); wrote('invite.add', i.name, `Создано приглашение «${i.name ?? 'без имени'}»`); return { ...i, url: `${location.origin}/join/Vq7mR2-example-kD9x` } }],
    ['DELETE', /^\/admin\/invites\/(.+)$/, (m) => { invites.splice(invites.findIndex(p => p.id === m[1]), 1) }],
    ['GET', /^\/invites\/(.+)$/, m => (m[1] === 'gone' ? fail(404, 'invite_gone', 'Приглашение больше не действует. Попросите новое у того, кто вас позвал.') : { serverName: 'Кинозал', invitedBy: 'Мира', expiresAt: at(5 * DAY) })],
    ['GET', /^\/admin\/audit$/, (_, q) => {
      const list = audit.filter(a => (!q.get('user') || a.by?.id === q.get('user')) && (!q.get('kind') || a.kind.split('.')[0] === q.get('kind')) && (!q.get('before') || a.at < audit.find(x => x.id === q.get('before'))!.at))
      return { items: list.slice(0, 20), next: list.length > 20 ? list[19]!.id : null }
    }],

    ['GET', /^\/admin\/flow$/, (_, q) => ({ items: flows.filter(f => (!q.get('user') || f.userId === q.get('user')) && (!q.get('bad') || Object.keys(f.trouble).length)), next: null })],
    ['GET', /^\/admin\/flow\/(.+)$/, (m): FlowDetails => { const flow = flows.find(f => f.id === m[1]) ?? gone(); return { flow, lines: flowLines(flow) } }],
    ['GET', /^\/admin\/schedule$/, () => schedule],
    ['POST', /^\/admin\/schedule\/(.+)\/run$/, (m) => { const s = schedule.find(x => x.key === m[1])!; s.running = true; setTimeout(() => Object.assign(s, { running: false, lastAt: at(0), lastMs: 2400, lastError: null, nextAt: at(s.everyMs) }), 2500) }],
    ['GET', /^\/admin\/logs$/, (_, q) => {
      const order = ['error', 'warn', 'info', 'debug', 'trace']
      const to = order.indexOf(q.get('level') ?? 'trace')
      if (q.get('after')) logs.unshift({ at: at(0), level: logTick++ % 5 === 3 ? 'warn' : 'info', target: 'http', text: `GET /api/titles 200 за ${20 + logTick} мс` })
      const list = logs.filter(l => order.indexOf(l.level) <= to && (!q.get('q') || `${l.target} ${l.text}`.toLowerCase().includes(q.get('q')!.toLowerCase())) && (!q.get('before') || l.at < q.get('before')!) && (!q.get('after') || l.at > q.get('after')!))
      return { items: list.slice(0, 100), next: list.length > 100 ? list[99]!.at : null }
    }],
    ['GET', /^\/admin\/search$/, (_, q): AdminHit[] => {
      const s = (q.get('q') ?? '').toLowerCase()
      const has = (n: string) => n.toLowerCase().includes(s)
      return [
        ...people.filter(p => has(p.name)).map((p): AdminHit => ({ kind: 'person', id: p.id, name: p.name, note: p.email ?? null, link: `/admin/people/${p.id}` })),
        ...cards.filter(c => has(c.title)).slice(0, 6).map((c): AdminHit => ({ kind: 'title', id: c.id, name: c.title, note: String(c.year), link: `/title/${c.id}` })),
        ...libraries.filter(l => has(l.name)).map((l): AdminHit => ({ kind: 'library', id: l.id, name: l.name, note: l.path, link: `/admin/libraries/${l.id}` })),
        ...plugins.filter(p => has(p.name)).map((p): AdminHit => ({ kind: 'plugin', id: p.id, name: p.name, note: p.version, link: `/admin/plugins/${p.id}`, icon: p.icon })),
      ]
    }],
    ['GET', /^\/admin\/keys$/, () => keys],
    ['POST', /^\/admin\/keys$/, (_, __, b) => { const k: ApiKey = { id: `k${keys.length + 1}`, name: b.name, scopes: b.scopes, createdAt: at(0), lastUsedAt: null }; keys.unshift(k); return { ...k, key: 'dck_example_only_9f2c41d0a7' } }],
    ['DELETE', /^\/admin\/keys\/(.+)$/, (m) => { keys.splice(keys.findIndex(k => k.id === m[1]), 1) }],
    ['GET', /^\/admin\/backup$/, () => backup],
    ['POST', /^\/admin\/backup$/, () => { backup = { ...backup, state: 'running' }; setTimeout(() => { backup = { at: at(0), sizeBytes: 85e6, state: 'ok', error: null } }, 2500) }],
    ['GET', /^\/admin\/settings\/export$/, () => ({ version: 1, settings: { serverName: 'Кинозал' } })],
    ['POST', /^\/admin\/settings\/import$/, (_, __, b) => (b?.version ? { changes: [{ kind: 'settings', name: 'serverName', action: 'change', text: 'serverName: Кинозал → Дача' }, { kind: 'settings', name: 'playback.crf', action: 'change', text: 'playback.crf: 21 → 23' }, { kind: 'source', name: 'Второй каталог', action: 'add', text: 'выключен, пока не введёте: ключ' }, { kind: 'profile', name: 'Обычное', action: 'skip', text: 'без изменений' }, { kind: 'preset', name: 'Гость', action: 'skip', text: 'без изменений' }] } : fail(400, 'bad_file', 'Это не файл настроек DalyCinema'))],
    ['GET', /^\/admin\/providers$/, () => providers],
    ['GET', /^\/admin\/libraries\/([^/]+)$/, m => libraries.find(l => l.id === m[1]) ?? gone()],
  ]
  if (mode !== 'old') return routes
  // Старый сервер: люди списком, остального нет
  return [['GET', /^\/admin\/users$/, () => people], ...routes.filter(r => !/users|providers/.test(r[1].source)).map(([m, re]): Route => [m, re, gone])]
}
/** Вход закрыт: ответ на любой запрос */
export function shut() {
  if (flags.get('me') === 'blocked') fail(403, 'blocked', '')
  if (flags.get('me') === 'expired') fail(403, 'access_expired', '')
}
