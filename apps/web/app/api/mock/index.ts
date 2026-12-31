// Моки для разработки без сервера: `?mock=1`. В сборку не попадают (см. api/client.ts).
// Данные — из макетов design/fixtures: все тайтлы и люди вымышлены.
import '../../../../../design/fixtures/data.js'
import type { AdminFile, AdminUser, AudioTrack, BlockedRelease, Brand, CalendarItem, Collection, ContinueItem, DiscoverItem, Download, DownloadRequest, Episode, Explore, ExploreFields, ExplorePage, FoundPerson, Friend, FriendBrief, FriendsView, Glance, Home, Follow, HistoryItem, Indexer, IndexerPreset, IndexerPreview, Library, ManualReleases, Marker, MarkerType, Me, MetadataHit, MissingItem, Notice, Page, Person, PlaybackSession, PlayTarget, QualityProfile, Recall, Release, Room, RoomHear, RoomLine, RoomSay, Season, SearchEvent, SearchResult, ServerSettings, Settings, SourceReport, SourceVisit, Stats, Sticker, Studio, SubtitleTrack, SystemInfo, TitleCard, TitleDetail, TitleFriend, TitlePrefs, TitleRelease, TitleReleases, TitleRequest, Version, Webhook } from '../types'
import { ApiFailure, type Socket } from '../client'
import { adminRoutes, moreSettings, shut } from './admin'
import { builtin, morePluginRoutes, withIcon } from './pluginsMore'
import { peoplePluginRoutes } from './pluginsPeople'
import { pluginRoutes, plugins, pluginSource, pluginSources, withLogin } from './plugins'
import { cinema } from './cinema'
import { agentRoutes, viaAgent } from './agent'
import { ownAgentRoutes } from './ownAgents'
import { hubMethods, hubRoutes } from './hub'
import { appFiles, appRoutes } from './apps'
import { pushRoutes } from './push'
import { liveStream, SIGNS } from './live'
import { taste } from './taste'
import { anime } from './anime'
import { lists } from './lists'
import { watching } from './watching'
import { dubs } from './dubs'
import { films } from './films'
import { recaps } from './recap'
import { ownShelves } from './shelves'
import { storeMock } from './store'

interface FxTitle { id: string, kind: 'series' | 'film' | 'anime', title: string, original: string, native?: string, year: number, country: string, genres: string[], rating: number, age: string, seasons?: number, episodes?: number, runtime: number, format?: string, studio?: string, director?: string, overview: string, backdrop: string, poster: string, still: string }
interface Fx {
  img: (id: number, w?: number, h?: number) => string
  titles: FxTitle[]
  saito: {
    staff: { role: string, name: string }[], cast: { character: string, actor: string, img: number }[]
    franchise: { id: string, label: string, year: number, img: number, watched: number, episodes: number, format: string, upcoming?: boolean }[]
    episodes: { n: number, title: string, runtime: number, img: number, watched?: boolean, progress?: number }[]
    markers: { type: MarkerType, start: number, end: number }[]
  }
  continueWatching: { id: string, sub: string, progress: number, img: number, label: string }[]
  shelves: { id: string, title: string, reason: string, items: string[] }[]
}
const fx = (window as unknown as { DC: Fx }).DC
const MIN = 60_000
const ago = (min: number) => new Date(Date.now() - min * MIN).toISOString()
/** ?empty=1 — первый запуск, ?role=viewer|none — другие права, ?dead=1 — плеер с ошибкой,
 *  ?explore=off|down|slow|new — витрина: без ключа TMDB, не отвечает, долго думает, новый человек,
 *  ?releases=none|empty|silent|slow — раздачи: нет источников, пусто, источники молчат, долгий поиск,
 *  ?plugins=none, ?catalogs=none — ещё ничего не поставили и не подключили,
 *  ?together=wait|drop|close — комната: второй не готов, связь рвётся, комнату закрывают,
 *  ?brand=1 — своё оформление входа, ?privacy=open — администратор видит историю,
 *  ?taste=, ?meaning=, ?net=, ?pick=, ?company= — рекомендации, см. taste.ts,
 *  ?ani= — аниме, см. anime.ts; ?imp= — перенос списков, см. lists.ts,
 *  ?mine=empty|slow|old — «Мои сериалы»: ничего не смотрит, долго думает, сервер о них не знает,
 *  ?spoil=1 — «без спойлеров» включено, ?trailer=none — у «Станции Сайто» нет трейлера,
 *  ?old=1 — сервер старше сайта: фильтров, плейлистов, правки и живого поиска нет,
 *  ?torrent=slow — всё идёт из медленной раздачи, ?role=viewer|finder|downloader|none|guest — кем вошли */
const flags = new URLSearchParams(location.search)

const toCard = (t: FxTitle, i: number): TitleCard => ({
  id: t.id, kind: t.kind === 'film' || t.format === 'Фильм' ? 'movie' : 'series', anime: t.kind === 'anime', title: t.title, originalTitle: t.original,
  year: t.year, rating: t.rating, ageRating: t.age, runtimeMs: t.runtime * MIN, genres: t.genres, overview: t.overview, poster: t.poster, backdrop: t.backdrop,
  seasonCount: t.seasons ?? 0, episodeCount: t.episodes ?? 0, hasDub: i % 5 !== 3, hasSubs: i % 4 !== 1, height: i % 3 ? 1080 : 2160,
  inList: i % 4 === 0, liked: 0, watched: i % 7 === 6, addedAt: ago(i * 1700),
})
const cards = new Map<string, TitleCard>(fx.titles.map((t, i) => [t.id, toCard(t, i)]))

/** Вне библиотеки: первые два уже заведены на сервере, но смотреть нечего */
const outside: FxTitle[] = ([
  ['lamplighter', 'series', 'Фонарщик с Верхней улицы', 'The Lamplighter', 2024, 'Дания', ['Драма', 'Детектив'], 1039, 3, 24, 'Каждый вечер он зажигает сорок фонарей. Однажды сорок первый загорается сам — на улице, которой нет на карте.'],
  ['paper-boats', 'film', 'Бумажные лодки', 'Paper Boats', 2023, 'Португалия', ['Драма'], 1015, 0, 0, 'Две сестры спускают по реке письма, которые так и не решились отправить.'],
  ['hoshi-no-eki', 'anime', 'Станция падающих звёзд', 'Hoshi no Eki', 2026, 'Япония', ['Фантастика', 'Приключения'], 1016, 1, 12, 'Грузовой лифт на орбиту обслуживают трое школьников и один очень старый кот.'],
  ['salt-road', 'series', 'Соляная дорога', 'Salt Road', 2022, 'Испания', ['История', 'Приключения'], 1018, 2, 16, 'Караван везёт соль через перевал, где по ночам кто-то переставляет вехи.'],
] as const).map(([id, kind, title, original, year, country, genres, img, seasons, episodes, overview]) => ({ id, kind, title, original, year, country, genres: [...genres], rating: 7.8, age: '12+', seasons, episodes, runtime: kind === 'film' ? 104 : 45, overview, backdrop: fx.img(img, 1920, 1080), poster: fx.img(img, 600, 900), still: fx.img(img, 640, 360) }))
const absent = new Set<string>()
/** Открытое из раздачи */
const streamed = new Set<string>()
function adopt(t: FxTitle) { if (!cards.has(t.id)) { cards.set(t.id, { ...toCard(t, 1), hasDub: false, hasSubs: false, height: null }); absent.add(t.id) } }
adopt(outside[0]!)
adopt(outside[1]!)
const discovered = (t: FxTitle, i: number): DiscoverItem => dub.mark({ provider: t.kind === 'anime' ? 'anilist' : 'tmdb', id: i + 1, kind: t.kind === 'film' ? 'movie' : 'series', anime: t.kind === 'anime', title: t.title, originalTitle: t.original, year: t.year, overview: t.overview, posterUrl: t.poster, backdropUrl: t.backdrop, rating: t.rating, genres: t.genres, titleId: cards.has(t.id) ? t.id : null, available: cards.has(t.id) && !absent.has(t.id), reason: null })
const card = (id: string) => cards.get(id) ?? notFound()
function notFound(): never { throw new ApiFailure(404, 'not_found', 'Не найдено') }

const settings: Settings = { audioLangs: ['ru', 'orig'], audioStudios: ['st1'], subtitleLang: 'ru', subtitleMode: 'auto', skip: { recap: 'ask', opening: 'ask', ending: 'ask', credits: 'ask' }, autoplayNext: true, quality: 'original', noSpoilers: flags.has('spoil') }
const dub = dubs({ flags, cards, settings })
const role = flags.get('role')
const me: Me = { ownPlugins: flags.get('ownPlugins') !== 'no', id: 'u1', name: 'Мира', email: 'mira@example.org', roles: role === 'none' ? [] : role === 'viewer' ? ['viewer'] : role === 'finder' ? ['viewer', 'finder'] : role === 'downloader' ? ['viewer', 'downloader', 'approver'] : ['viewer', 'downloader', 'approver', 'admin'], settings, privacy: { adminsSeeHistory: flags.get('privacy') === 'open' } }

const audio: AudioTrack[] = [
  { id: 'a1', lang: 'ru', langName: 'Русский', studioId: 'st1', studio: 'Jaskier', dubType: 'multi', codec: 'eac3', channels: 6, external: true, offsetMs: 0, default: true },
  { id: 'a2', lang: 'ru', langName: 'Русский', studioId: 'st2', studio: 'AniLibria', dubType: 'multi', codec: 'aac', channels: 2, external: false, offsetMs: 0, default: false },
  { id: 'a3', lang: 'ru', langName: 'Русский', studioId: 'st3', studio: 'StudioBand', dubType: 'multi', codec: 'aac', channels: 2, external: true, offsetMs: 120, default: false },
  { id: 'a4', lang: 'ja', langName: 'Японский', dubType: 'original', codec: 'flac', channels: 2, external: false, offsetMs: 0, default: false },
]
const subtitles: SubtitleTrack[] = [
  { id: 's1', lang: 'ru', langName: 'Русский', format: 'ass', forced: true, sdh: false, external: false, default: true },
  { id: 's2', lang: 'ru', langName: 'Русский', format: 'ass', forced: false, sdh: false, external: false, default: false },
  { id: 's3', lang: 'en', langName: 'Английский', format: 'srt', forced: false, sdh: false, external: true, default: false },
]
const versions: Version[] = [
  { id: 'v1', label: '1080p BluRay', width: 1920, height: 1080, codec: 'hevc', sizeBytes: 1.4e9, durationMs: 1_450_000, container: 'mkv', streaming: false, audio, subtitles, path: '/media/anime/Saito-eki no Yoru/S02/[Kawa-Subs] Saito-eki no Yoru - S02E07 [BD 1080p HEVC].mkv' },
  { id: 'v2', label: '720p WEB-DL', width: 1280, height: 720, codec: 'h264', sizeBytes: 650e6, durationMs: 1_450_000, container: 'mkv', streaming: false, audio: audio.slice(1, 2).concat(audio[3]!), subtitles: subtitles.slice(2), path: '/media/anime/Saito-eki no Yoru/S02/Saito-eki.no.Yoru.S02E07.720p.WEB-DL.mkv' },
]
let markers: Marker[] = fx.saito.markers.map((m, i) => ({ id: `m${i}`, type: m.type, startMs: m.start * 1000, endMs: m.end * 1000, confidence: 0.92, verified: false, source: 'audio' }))

const NAMES = ['Тишина в эфире', 'Первый снег', 'Карта без дорог', 'Гость в полночь', 'Обратный отсчёт', 'Письмо с севера', 'Долгий вечер', 'Точка на радаре', 'Чужие следы', 'Возвращение']
const epCache = new Map<string, Episode[]>()
function episodes(id: string, season: number): Episode[] {
  const key = `${id}:${season}`
  const c = card(id)
  if (!epCache.has(key)) {
    const count = Math.ceil(c.episodeCount / Math.max(1, c.seasonCount))
    const src = id === 'saito' && season === 2 ? fx.saito.episodes : Array.from({ length: count }, (_, i) => ({ n: i + 1, title: NAMES[i % NAMES.length]!, runtime: Math.round(c.runtimeMs! / MIN), img: [1022, 1036, 227, 232, 1078, 1033, 1064, 117, 220, 1021][(i + season) % 10]!, watched: id === 'saito', progress: undefined as number | undefined }))
    epCache.set(key, src.map(e => ({
      id: `${id}-${season}-${e.n}`, season, number: e.n, title: e.title, still: fx.img(e.img, 640, 360), durationMs: e.runtime * MIN,
      overview: id === 'saito' && e.n === 7 ? 'Поезд останавливается в туннеле, которого нет на схеме. Мио слышит объявление с именем пассажира, который ещё не садился.' : id === 'saito' && e.n === 6 ? 'В радиорубке на семь минут пропадает звук. Мио и Тацуя сверяют записи дежурных и находят одну и ту же паузу за каждый год, начиная с открытия станции. Смотритель просит отдать плёнку, но Мио прячет её в шкафчик с забытыми вещами.' : e.n % 3 ? 'Смотритель находит в расписании строку, которую вчера никто не писал, и просит Мио не оглядываться.' : null,
      airDate: ago((c.episodeCount - e.n) * 7 * 1440 - 4 * 7 * 1440), available: !(id === 'saito' && season === 2 && e.n === 12), hasDub: e.n < 11, hasSubs: true,
      positionMs: Math.round((e.progress ?? 0) * e.runtime * MIN), watched: !!e.watched,
    })))
  }
  return epCache.get(key)!
}
const allEpisodes = (id: string) => Array.from({ length: card(id).seasonCount }, (_, i) => episodes(id, i + 1)).flat()
const seenBefore = (id: string, at: string) => { const all = allEpisodes(id); return all.slice(0, all.findIndex(e => e.id === at)).filter(e => e.watched).reverse() }
const positions: Record<string, number> = Object.fromEntries(fx.continueWatching.map(c => [c.id, c.progress]))
function target(id: string): PlayTarget {
  const c = card(id)
  if (c.kind === 'movie') { const p = positions[id] ?? 0; return { titleId: id, positionMs: p * c.runtimeMs!, durationMs: c.runtimeMs!, state: p ? 'resume' : c.watched ? 'rewatch' : 'start' } }
  const list = allEpisodes(id)
  const e = list.find(x => x.positionMs > 0 && !x.watched) ?? list.find(x => !x.watched) ?? list[0]!
  const p = e.positionMs || (positions[id] ?? 0) * e.durationMs!
  return { titleId: id, episodeId: e.id, season: e.season, episode: e.number, episodeTitle: e.title, positionMs: p, durationMs: e.durationMs!, state: p ? 'resume' : e.number > 1 ? 'next' : 'start', recall: seenBefore(id, e.id).some(x => x.overview) ? ago((flags.get('recall') === 'long' ? 24 : 2) * 1440) : null }
}
const person = (name: string, job: string, img?: number, r?: string): Person => ({ id: `p-${name}`, name, job, role: r, photo: img ? fx.img(img, 300, 300) : null })
const people = [...fx.saito.cast.map(c => person(c.actor, 'Актёр', c.img, c.character)), ...fx.saito.staff.filter(s => s.role !== 'Студия').map(s => person(s.name, s.role))]

let selection = { versionId: 'v1', audioTrackId: 'a1', subtitleTrackId: 's1' as string | null }
const prefs = new Map<string, TitlePrefs>()
function detail(id: string): TitleDetail {
  const t = [...fx.titles, ...outside].find(x => x.id === id) ?? notFound()
  const available = !absent.has(id)
  const c = card(id)
  const seasons: Season[] = Array.from({ length: c.seasonCount }, (_, i) => { const e = episodes(id, i + 1); return { id: `${id}-${i + 1}`, number: i + 1, episodeCount: e.length, watchedCount: e.filter(x => x.watched).length } })
  return {
    ...c, nativeTitle: t.native, countries: [t.country], studios: t.studio ? [t.studio] : [], seasons, available, target: available ? target(id) : null, versions: available ? versions.map(v => ({ ...v, streaming: streamed.has(id) })) : [], selection, prefs: prefs.get(id) ?? {},
    cast: people.filter(p => p.job === 'Актёр'), crew: t.director ? [person(t.director, 'Режиссёр')] : people.filter(p => p.job !== 'Актёр'),
    franchise: id === 'saito' ? fx.saito.franchise.map((f, i) => ({ titleId: i === 2 ? 'saito' : `x${i}`, title: f.label, year: f.year, relation: f.format, backdrop: fx.img(f.img, 480, 270), current: i === 2, watched: f.watched >= f.episodes, available: !f.upcoming })) : [],
    externalIds: { tmdb: 1, anilist: c.anime ? 1 : null },
    request: requests.find(x => x.title.id === id && (x.user.id === me.id || (x.state === 'pending' && me.roles.includes('approver')))) ?? null, follow: me.roles.includes('downloader') ? follows.get(id) ?? null : null,
  }
}

function catalog(q: URLSearchParams): Page<TitleCard> {
  const b = (k: string) => (q.has(k) ? q.get(k) === 'true' : null)
  const [y1, y2] = (q.get('year') ?? '').split('-').map(Number)
  let list = [...cards.values()].filter(c => (!q.get('kind') || c.kind === q.get('kind')) && (b('anime') == null || c.anime === b('anime')) && (!q.get('genre') || c.genres.includes(q.get('genre')!))
    && (b('inList') == null || c.inList === b('inList')) && (b('watched') == null || c.watched === b('watched')) && (!q.get('q') || c.title.toLowerCase().includes(q.get('q')!.toLowerCase())) && (!y1 || (c.year! >= y1 && c.year! <= (y2 || y1))))
  const sort = q.get('sort')
  const by: Record<string, (a: TitleCard, b: TitleCard) => number> = { title: (a, b) => a.title.localeCompare(b.title), year: (a, b) => b.year! - a.year!, rating: (a, b) => b.rating! - a.rating!, added: (a, b) => b.addedAt.localeCompare(a.addedAt) }
  if (sort && by[sort]) list = list.sort(by[sort])
  const total = list.length
  if (flags.get('empty')) list = []
  return { items: list, nextCursor: null, total: flags.get('empty') ? 0 : total }
}

const libraries: Library[] = flags.get('empty') ? [] : [
  { id: 'l1', name: 'Фильмы', kind: 'movies', path: '/media/movies', enabled: true, titleCount: 212, fileCount: 341, lastScanAt: ago(42), scanning: false },
  { id: 'l2', name: 'Сериалы', kind: 'series', path: '/media/series', enabled: true, titleCount: 48, fileCount: 1204, lastScanAt: ago(42), scanning: true },
  { id: 'l3', name: 'Аниме', kind: 'anime', path: '/media/anime', enabled: true, titleCount: 63, fileCount: 1820, lastScanAt: ago(300), scanning: false },
]
const downloads: Download[] = [
  { id: 'd0', name: 'Река в тумане — 1 сезон [1080p WEB-DL]', state: 'watch', keep: false, followed: false, removable: false, sizeBytes: 14.2e9, doneBytes: 2.6e9, downBps: 3.1e6, upBps: 0.4e6, peers: 18, libraryId: 'l2', libraryName: 'Сериалы', titleId: 'fog-river', files: [], addedAt: ago(8) },
  { id: 'd1', name: 'Hikari no Wa — 1 сезон [1080p WEB-DL]', state: 'downloading', keep: true, followed: true, removable: false, sizeBytes: 16.8e9, doneBytes: 7.1e9, downBps: 11.4e6, upBps: 1.2e6, peers: 34, etaMs: 14 * MIN, libraryId: 'l3', libraryName: 'Аниме', files: Array.from({ length: 12 }, (_, i) => ({ index: i, path: `Hikari no Wa/Hikari.no.Wa.S01E${String(i + 1).padStart(2, '0')}.1080p.mkv`, sizeBytes: 1.4e9, selected: true, video: true, doneBytes: i < 5 ? 1.4e9 : 0.1e9 })), addedAt: ago(20) },
  { id: 'd2', name: 'Last Car (2025) 2160p WEB-DL HDR', state: 'paused', keep: true, followed: false, removable: false, sizeBytes: 21e9, doneBytes: 3e9, downBps: 0, upBps: 0, peers: 0, libraryId: 'l1', libraryName: 'Фильмы', files: [], addedAt: ago(90) },
  { id: 'd3', name: 'Canyon.S02.1080p', state: 'error', keep: true, followed: false, removable: false, error: 'На диске кончилось место', sizeBytes: 30e9, doneBytes: 12e9, downBps: 0, upBps: 0, peers: 0, libraryId: 'l2', libraryName: 'Сериалы', files: [], addedAt: ago(200) },
  { id: 'd4', name: 'Высота (2026) 1080p', state: 'done', keep: true, followed: false, removable: true, sizeBytes: 9.2e9, doneBytes: 9.2e9, downBps: 0, upBps: 0, peers: 0, libraryId: 'l1', libraryName: 'Фильмы', titleId: 'height', files: [], addedAt: ago(1500) },
]
const files: AdminFile[] = [
  { id: 'f1', path: '/media/anime/Непонятное/[Group] Kiri 03 (BD).mkv', kind: 'video', sizeBytes: 1.1e9, durationMs: 24 * MIN, state: 'unmatched', guess: { title: 'Kiri', episode: 3 } },
  { id: 'f2', path: '/media/anime/Saito-eki no Yoru/Rus Sound/Jaskier/08.mka', kind: 'audio', sizeBytes: 90e6, durationMs: 24 * MIN, state: 'unmatched', guess: { title: 'Saito-eki no Yoru', episode: 8, studio: 'Jaskier' } },
  { id: 'f3', path: '/media/movies/old/film_final_2.avi', kind: 'video', sizeBytes: 700e6, durationMs: 98 * MIN, state: 'unmatched', guess: { title: 'film final 2' } },
]
const studios: Studio[] = [{ id: 'st1', name: 'Jaskier', aliases: ['Яскьер'], trackCount: 412 }, { id: 'st2', name: 'AniLibria', aliases: ['Anilibria.TV', 'АниЛибрия'], trackCount: 980 }, { id: 'st3', name: 'StudioBand', aliases: ['Студийная Банда'], trackCount: 230 }]
const users: AdminUser[] = [
  { ...me, idpAdmin: true, lastSeenAt: ago(0), createdAt: ago(90000), avatarUrl: null },
  { id: 'u2', name: 'Лев', email: 'lev@example.org', roles: [], idpAdmin: false, lastSeenAt: ago(12), createdAt: ago(12) },
  { id: 'u3', name: 'Ника', email: null, roles: ['viewer', 'downloader'], idpAdmin: false, lastSeenAt: ago(1600), createdAt: ago(40000) },
  { id: 'u4', name: 'Тая', email: 'taya@example.org', roles: ['viewer'], idpAdmin: false, lastSeenAt: ago(300), createdAt: ago(20000), libraryIds: ['l1', 'l3'], maxAge: 12 },
]
const presets: IndexerPreset[] = [{
  key: 'archive', name: 'Internet Archive', description: 'Фильмы и передачи в общественном достоянии и под свободными лицензиями', kind: 'json',
  url: 'https://archive.org/advancedsearch.php?q={q}+AND+mediatype:movies&fl[]=identifier,title,item_size,publicdate&rows=50&output=json',
  config: { rows: 'response.docs', fields: { title: { select: 'title' }, link: { template: 'https://archive.org/download/{identifier}/{identifier}_archive.torrent' }, details: { template: 'https://archive.org/details/{identifier}' }, size: { select: 'item_size' }, published: { select: 'publicdate' } } },
}]
const indexers: Indexer[] = flags.get('empty') ? [] : [
  { id: 'i1', name: 'Полка кинолюбов', kind: 'html', url: 'https://kino.example.org/search?q={q}', config: { rows: 'table.results tr', fields: { title: { select: 'a.title' }, details: { select: 'a.title', attr: 'href' }, size: { select: 'td.size' }, seeders: { select: 'td.seeds', regex: '(\\d+)' } }, details: { link: { select: 'a.magnet', attr: 'href' } }, auth: { url: 'https://kino.example.org/login', fields: { login: '{username}', pass: '{password}', remember: '1' }, check: 'a.logout' } }, hasKey: false, hasCookie: true, hasLogin: true, enabled: true, viaAgent, lastOkAt: ago(15), priority: 5, stats: { searches: 214, failures: 3, avgMs: 840, taken: 17 } },
  { id: 'i3', name: 'Киноклуб', kind: 'html', url: 'https://films.example.org/search?q={q}', config: { fields: {} }, hasKey: false, hasCookie: false, enabled: true, lastOkAt: ago(12), priority: 22, stats: { searches: 41, failures: 0, avgMs: 1800, taken: 3 }, changedAt: ago(180) },
  { id: 'i2', name: 'Домашняя лента', kind: 'rss', url: 'https://feed.example.org/rss?q={q}', config: { fields: {} }, hasKey: false, hasCookie: false, enabled: true, lastError: 'Не отвечает: connection refused', priority: 20, stats: { searches: 96, failures: 31, avgMs: 4100, taken: 2 }, pausedUntil: ago(-40) },
]
const releases = (id: string, season: number, episode: number | null): TitleReleases => {
  const name = card(id).originalTitle!
  const mode = flags.get('releases')
  if (mode === 'none') return { items: [], failed: [], indexers: 0 }
  if (mode === 'empty') return { items: [], failed: [], indexers: 2 }
  if (mode === 'silent') return { items: [], failed: [{ indexer: 'Полка кинолюбов', error: 'Не отвечает' }, { indexer: 'Домашняя лента', error: 'HTTP 503' }], indexers: 2 }
  const count = episodes(id, season || 1).length
  const movie = card(id).kind === 'movie'
  const code = movie ? '(2023)' : `S${String(season).padStart(2, '0')}${episode ? `E${String(episode).padStart(2, '0')}` : ''}`
  const row = (n: number, height: number, studios: string[], langs: string[], sizeBytes: number, seeders: number, from: number, to: number, more: Partial<TitleRelease> = {}): TitleRelease => ({ id: `r${n}`, title: `${name} ${code} ${height ? `${height}p` : 'DVDRip'} ${height > 1080 ? 'WEB-DL HDR' : height > 700 ? 'WEB-DL' : ''} [${studios.join(', ') || langs.join('+')}]`, indexer: n % 2 ? 'Полка кинолюбов' : 'Internet Archive', sizeBytes, seeders, leechers: 2, publishedAt: ago(n * 9000), height, codec: 'hevc', langs, studios, source: `magnet:?xt=urn:btih:${n}`, seasons: movie ? [] : [season], episodes: movie ? null : episode ? { from: episode, to: episode } : to ? { from, to } : null, recommended: n === 1, rip: 'WEB-DL', hdr: height > 1080 ? 'hdr10' : null, score: 100 - n * 5, original: langs.includes('en'), voice: studios.length ? 'multi' : null, ...more })
  return { items: [row(1, 1080, ['Jaskier', 'AniLibria'], ['ru', 'en'], 16.8e9, 84, 1, count), row(2, 2160, ['StudioBand'], ['ru', 'en'], 48e9, 21, 0, 0), row(3, 1080, [], ['en'], 9.4e9, 40, 1, Math.ceil(count / 2)), row(4, 720, ['AniLibria'], ['ru'], 5.1e9, 7, 1, count), row(5, 0, ['Северные голоса'], ['ru'], 3.4e9, 109, 1, count, { height: null, sd: true, rip: 'DVDRip', score: 45 }), row(6, 360, [], ['ru'], 1.2e9, 240, 1, count, { rip: 'TVRip', voice: 'single', score: 30, subs: ['en'] }), row(7, 1080, ['Северные голоса'], ['ru', 'en'], 99e9, 32, 1, count * 3, { rip: 'BDRip', voice: 'dub', subs: ['ru', 'en'], score: 82, seasons: movie ? [] : [1, 2, 3] })], failed: [{ indexer: 'Домашняя лента', error: 'Не отвечает' }], indexers: 3 }
}
/** Ручной поиск: к тем же раздачам — отброшенные сервером */
const manual = (id: string, season: number, episode: number | null, q: string): ManualReleases => {
  const base = releases(id, season, episode)
  if (!base.items.length) return { ...base, queries: [q || card(id).originalTitle!] }
  const refused: [string, string, number, number][] = [['CAMRip', 'Запись с экрана', 2.1e9, 310], ['1080p WEB-DL [ES]', 'Нет русской озвучки', 11e9, 52], ['2160p REMUX', 'Слишком большая: 38 ГБ на час', 210e9, 9], ['OST FLAC', 'Это саундтрек, а не видео', 0.4e9, 4]]
  return {
    ...base, queries: q ? [q] : [`${card(id).originalTitle} ${card(id).kind === 'movie' ? card(id).year : `S0${season}`}`, card(id).title],
    items: [...(q === 'пусто' ? [] : base.items), ...refused.map(([tail, rejected, sizeBytes, seeders], i) => ({ ...base.items[0]!, id: `x${i}`, title: `${card(id).originalTitle} ${tail}`, sizeBytes, seeders, height: tail.includes('2160') ? 2160 : tail.includes('1080') ? 1080 : null, studios: [], langs: tail.includes('ES') ? ['es'] : [], seasons: [], episodes: null, recommended: false, rejected }))],
  }
}
/** Раздачу открыли со страницы тайтла: через пару секунд её серии в каталоге */
function startDownload(b: DownloadRequest): Download {
  const keep = b.keep ?? true
  const c = b.titleId ? card(b.titleId) : null
  const d: Download = { id: `d${Date.now()}`, name: `${c?.originalTitle ?? 'Kiri no Sakura'} [1080p WEB-DL]`, state: 'metadata', keep, followed: false, removable: false, sizeBytes: 16.8e9, doneBytes: 0.2e9, downBps: 4.2e6, upBps: 0, peers: 12, libraryId: b.libraryId ?? 'l2', libraryName: 'Сериалы', titleId: b.titleId, files: [], addedAt: ago(0) }
  downloads.unshift(d)
  setTimeout(() => {
    d.state = keep ? 'downloading' : 'watch'
    if (!c) return
    absent.delete(c.id)
    streamed.add(c.id)
    if (b.season != null) for (const e of episodes(c.id, b.season)) e.available = true
  }, 2500)
  return d
}

// ─── Слежение, заявки, профили ───
const follows = new Map<string, Follow>(flags.get('empty') ? [] : [
  ['saito', { mode: 'all', season: null, seasons: [], action: 'download', profileId: null, checkedAt: ago(130), nextAt: ago(-50), lastResult: 'Нашли две раздачи, но в обеих нет русской озвучки', missing: 1 }],
  ['fog-river', { mode: 'future', season: null, seasons: [], action: 'watch', profileId: null, checkedAt: ago(20), nextAt: ago(-100), lastResult: null, missing: 0 }],
])
const askers = { nika: { id: 'u3', name: 'Ника', avatarUrl: null }, lev: { id: 'u2', name: 'Лев', avatarUrl: null }, me: { id: me.id, name: me.name, avatarUrl: null } }
let requests: TitleRequest[] = flags.get('empty') ? [] : [
  { id: 'q1', title: cards.get('lamplighter')!, user: askers.nika, seasons: [1, 2], note: 'Хочу посмотреть с мамой на каникулах', state: 'pending', reason: null, createdAt: ago(90) },
  { id: 'q2', title: cards.get('kodama-forest')!, user: askers.lev, seasons: null, note: null, state: 'pending', reason: null, createdAt: ago(1500) },
  { id: 'q3', title: cards.get('height')!, user: askers.nika, seasons: null, note: null, state: 'available', reason: null, createdAt: ago(6000) },
  { id: 'q4', title: cards.get('paper-boats')!, user: askers.me, seasons: null, note: null, state: 'declined', reason: 'Нет раздач с хорошим звуком', createdAt: ago(9000) },
]
const seen = () => (me.roles.includes('approver') ? requests : requests.filter(x => x.user.id === me.id))
function calendar(from: string, to: string): CalendarItem[] {
  if (flags.get('empty')) return []
  const day = (n: number) => { const d = new Date(`${from}T12:00:00`); d.setDate(d.getDate() + n); return d.toLocaleDateString('sv') }
  const now = new Date().toLocaleDateString('sv')
  const ep = (id: string, season: number, n: number) => episodes(id, season)[n]!
  const row = (n: number, id: string, episode: Episode | null, late = false): CalendarItem => { const date = day(n); return { date, title: card(id), episode, state: date > now ? 'upcoming' : late ? 'missing' : 'available', followed: follows.has(id) } }
  return [
    row(0, 'saito', ep('saito', 2, 10)), row(0, 'fog-river', ep('fog-river', 1, 2)), row(1, 'saito', ep('saito', 2, 11), true), row(1, 'height', null),
    ...[0, 1, 2, 3].map(n => row(3, 'fog-river', ep('fog-river', 1, n))), row(3, 'northern-light', ep('northern-light', 1, 4)), row(5, 'canyon', null), row(6, 'saito', ep('saito', 2, 11)),
  ].filter(x => x.date <= to)
}
const missing = (): MissingItem[] => (flags.get('empty') ? [] : [
  { title: card('saito'), episodes: episodes('saito', 2).filter(e => !e.available), follow: follows.get('saito') ?? null },
  { title: card('northern-light'), episodes: [...episodes('northern-light', 1).slice(2, 5), episodes('northern-light', 1)[6]!].filter(Boolean), follow: follows.get('northern-light') ?? null },
  { title: card('height'), episodes: [], follow: follows.get('height') ?? null },
])
const profiles: QualityProfile[] = [
  { id: 'p1', name: 'Обычный', isDefault: true, heights: [1080, 720], upgradeTo: 1080, sources: ['bluray', 'web'], langs: ['ru'], studioIds: ['st1', 'st2'], requireLang: true, codecs: [], minSeeders: 1, maxGbPerHour: 8, words: { require: [], ban: ['CAM', 'TS'], prefer: [] } },
  { id: 'p2', name: 'Для большого экрана', isDefault: false, heights: [2160, 1080], upgradeTo: 2160, sources: ['bluray'], langs: ['ru', 'en'], studioIds: [], requireLang: false, codecs: ['hevc'], minSeeders: 3, maxGbPerHour: null, words: { require: [], ban: [], prefer: ['HDR'] } },
]
let blocked: BlockedRelease[] = flags.get('empty') ? [] : [
  { id: 'b1', name: 'Hikari no Wa S01 1080p WEB-DL [Kawa-Subs]', reason: 'Звук отстаёт на полсекунды', at: ago(400) },
  { id: 'b2', name: 'Last.Car.2025.2160p.WEB-DL.HDR', reason: 'Не качалась двое суток', at: ago(5200) },
]
const events: SearchEvent[] = flags.get('empty') ? [] : [
  { at: ago(130), kind: 'found', title: 'Станция Сайто', release: 'Saito-eki no Yoru S02E12 1080p WEB-DL', indexer: 'Полка кинолюбов', reason: 'Нет русской озвучки, а профиль «Обычный» без неё не берёт' },
  { at: ago(300), kind: 'taken', title: 'Река в тумане', release: 'Fog River S01 1080p WEB-DL [Jaskier]', indexer: 'Internet Archive', reason: 'Лучшая из девяти: 1080p, любимая студия, 84 раздают' },
  { at: ago(900), kind: 'upgraded', title: 'Высота', release: 'Height 2026 1080p BluRay', indexer: 'Полка кинолюбов', reason: 'Было 720p, стало 1080p' },
  { at: ago(1700), kind: 'failed', title: 'Последний вагон', release: 'Last.Car.2025.2160p.WEB-DL.HDR', indexer: 'Домашняя лента', reason: 'За шесть часов не нашлось ни одного участника. Взяли следующую' },
  { at: ago(5200), kind: 'blocked', title: 'Последний вагон', release: 'Last.Car.2025.2160p.WEB-DL.HDR', indexer: 'Домашняя лента', reason: 'Не качалась двое суток' },
]
const preview = (kind: Indexer['kind']): IndexerPreview => ({
  ok: true, status: 200, rows: 3,
  sample: kind === 'json' ? JSON.stringify({ response: { numFound: 3, docs: [{ identifier: 'paper-boats-2023', title: 'Paper Boats (2023) 1080p', item_size: 4_200_000_000 }] } }, null, 2) : '<table class="results">\n  <tr>\n    <td><a class="title" href="/t/481">Paper Boats (2023) 1080p WEB-DL</a></td>\n    <td class="size">4,2 GB</td>\n    <td class="seeds">34 раздают</td>\n  </tr>\n  …\n</table>',
  items: [{ title: 'Paper Boats (2023) 1080p WEB-DL', link: kind === 'html' ? null : 'https://example.org/481.torrent', details: 'https://kino.example.org/t/481', sizeBytes: 4.2e9, seeders: 34, leechers: 2, publishedAt: ago(9000) }, { title: 'Paper Boats (2023) 720p', link: 'magnet:?xt=urn:btih:1', details: null, sizeBytes: 1.8e9, seeders: 11, leechers: 0, publishedAt: ago(20000) }, { title: 'Paper Boats — саундтрек', link: null, details: null, sizeBytes: 0, seeders: null, leechers: null, publishedAt: null }],
})
let server: ServerSettings = { serverName: 'Кинозал', metadataLang: 'ru', tmdbConfigured: true, hwaccel: 'auto', maxTranscodes: 2, markersEnabled: true, storyboardsEnabled: true, autoSubtitles: true, downloadLimitBps: null, uploadLimitBps: 2e6, cacheLimitGb: 20, lookInside: true }
let cacheUsed = 12.4e9
const ready4k = { todo: 9, queued: 0, ready: 3, readyBytes: 7.9e9, reason: null }
const hit = (t: FxTitle): MetadataHit => ({ provider: 'tmdb', id: t.year, kind: t.kind === 'film' ? 'movie' : 'series', title: t.title, originalTitle: t.original, year: t.year, overview: t.overview, posterUrl: t.poster })

function session(body: { titleId: string, episodeId?: string, quality?: PlaybackSession['quality'], audioTrackId?: string, subtitleTrackId?: string | null, versionId?: string }): PlaybackSession {
  if (flags.get('dead')) throw new ApiFailure(500, 'ffmpeg', 'ffmpeg не смог открыть файл')
  const c = card(body.titleId)
  const eps = c.kind === 'series' ? allEpisodes(c.id).filter(e => e.available) : []
  const i = Math.max(0, eps.findIndex(e => e.id === (body.episodeId ?? target(c.id).episodeId)))
  const e = eps[i]
  if (body.audioTrackId) selection = { ...selection, audioTrackId: body.audioTrackId }
  if (body.subtitleTrackId !== undefined) selection = { ...selection, subtitleTrackId: body.subtitleTrackId }
  const version = versions.find(v => v.id === body.versionId) ?? versions[0]!
  const vtt = 'WEBVTT\n\n' + Array.from({ length: 240 }, (_, n) => `${stamp(n * 6 + 1)} --> ${stamp(n * 6 + 5)}\n${n % 5 === 2 ? '<i>В этом поезде нет машиниста.</i>\n— Тогда кто объявляет станции?' : ['Последний поезд ушёл в 23:58.', 'Мио, не оглядывайся.', 'Ты помнишь его имя?'][n % 3]}`).join('\n\n')
  const streaming = streamed.has(c.id) || flags.get('torrent') === 'slow'
  // Кусками: `?part=N` дописывается к data-адресу и попадает в примечание, а повторы плеер выбросит сам
  const url = streaming ? `data:text/vtt;charset=utf-8,${encodeURIComponent(`${vtt}\n\nNOTE `)}` : URL.createObjectURL(new Blob([vtt], { type: 'text/vtt' }))
  const assUrl = `data:text/plain;charset=utf-8,${encodeURIComponent(`[Script Info]\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Речь,Arial,64,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,3,0,2,60,60,60,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n${Array.from({ length: 240 }, (_, n) => `Dialogue: 0,${stamp(n * 6 + 1).slice(1, -1)},${stamp(n * 6 + 6).slice(1, -1)},Речь,,0,0,0,,Реплика ${n + 1}`).join('\n')}\nComment: `)}`
  return {
    id: `ses${Date.now()}`, title: c, episode: e, next: eps[i + 1], prev: eps[i - 1], mode: 'direct', url: '/_mock/video.mp4',
    decision: { video: 'direct', audio: 'transcode', reason: 'Браузер не умеет E-AC-3' }, quality: body.quality ?? 'original', qualities: ['original', '720', '480'], durationMs: 1_450_000,
    positionMs: e?.watched ? 0 : Math.min(1_300_000, e?.positionMs || (positions[c.id] ?? 0) * 1_450_000), version, versions, findSubtitles: plugins.some(x => x.enabled && x.provides.includes('subtitles')), selection: { ...selection, versionId: version.id }, subtitles: version.subtitles.map(s => ({ ...s, vttUrl: url, assUrl: streaming && s.format === 'ass' ? assUrl : null, partMs: streaming ? 300_000 : null })), fonts: [], streaming,
    markers: c.kind === 'series' ? markers : [], skip: { ...settings.skip, ...prefs.get(c.id)?.skip }, storyboard: { url: '/_mock/sprite-{n}.jpg', width: 240, height: 136, columns: 10, rows: 10, intervalMs: 10_000, count: 145 },
  }
}

// ─── Витрина: библиотека вперемешку с тем, чего на сервере нет ───
const wide = () => { const t = flags.get('empty') ? [] : fx.titles; const all = [...outside, ...t].map((x, i) => ({ t: x, d: discovered(x, i) })); return all.sort((a, b) => (a.d.id * 7) % 11 - (b.d.id * 7) % 11) }
const advice = taste({ flags, all: () => wide().map(x => x.d) })
const logo = (inner: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" width="200" height="60" font-family="Arial" font-weight="900" font-size="34" text-anchor="middle">${inner}</svg>`)}`
const brands: Brand[] = [
  { id: 'b-meridian', name: 'Meridian', logoUrl: logo('<rect width="200" height="60" fill="#d8232a"/><text x="100" y="42" fill="#fff">MERIDIAN</text>') },
  { id: 'b-nordlys', name: 'Nordlys Pictures', logoUrl: logo('<text x="100" y="42" fill="#000">nordlys</text>') },
  { id: 'b-lantern', name: 'Lantern', logoUrl: logo('<circle cx="100" cy="30" r="29" fill="#0a56c4"/><text x="100" y="42" fill="#fff">L</text>') },
  { id: 'b-tidewater', name: 'Tidewater Television', logoUrl: null },
  { id: 'b-halfmoon', name: 'Half Moon', logoUrl: logo('<text x="100" y="42" fill="#fff">half moon</text>') },
  { id: 'b-kawa', name: 'Kawa Animation', logoUrl: 'data:image/png;base64,broken' },
  { id: 'b-orchard', name: 'Orchard Row', logoUrl: logo('<text x="100" y="42" fill="#2a9d5c">ORCHARD</text>') },
]
const FILMS = films(flags)
const RECAP = recaps(flags, () => [...cards.values()].filter(c => !absent.has(c.id)))
const SHELVES: [id: string, title: string, reason: string | null, sections: string][] = [
  ['trending', 'Сейчас смотрят', null, 'all movies series anime'], ['for-you', 'Для вас', 'По оценкам и тому, что вы досматриваете', 'all'], ['because', 'Похоже на «Станцию Сайто»', null, 'all'],
  ['movies-now', 'Новинки кино', null, 'all'], ...FILMS.shelves, ['series-popular', 'Популярные сериалы', null, 'all series'], ['series-whole', 'Можно смотреть целиком', 'Последний сезон вышел полностью', 'series'], ['anime-season', 'Что взять в этом сезоне', null, 'all anime'], ['movies-top', 'Высокие оценки', null, 'all movies series'], ['upcoming', 'Скоро выйдут', null, 'all movies'], ['plugin:weekend', 'Кино на выходные', null, 'all'],
]
const inSection = (d: DiscoverItem, s: string | null) => (s === 'movies' || s === 'movie' ? d.kind === 'movie' && !d.anime : s === 'series' ? d.kind === 'series' && !d.anime : s === 'anime' ? d.anime : true)
/** Полка сезона — сразу за «Для вас» */
function withSeason(shelves: Explore['shelves'], section: string, all: DiscoverItem[]): Explore['shelves'] {
  if (section !== 'all' && section !== 'movies') return shelves
  const n = Math.max(shelves.findIndex(s => s.id === 'for-you'), 0) + 1
  return [...shelves.slice(0, n), RECAP.shelf(all), ...shelves.slice(n)]
}
function explore(section: string): Explore {
  if (flags.get('explore') === 'down') throw new ApiFailure(502, 'metadata', 'База описаний не ответила')
  if (flags.get('explore') === 'off') return { enabled: false, spotlight: [], shelves: [], brands: [] }
  const all = wide().map(x => FILMS.mark(x.d)).filter(d => inSection(d, section) && advice.kept(d))
  if (!all.length) return { enabled: true, spotlight: [], shelves: [], brands }
  const fresh = flags.get('taste') === 'old' ? [] : advice.shelves
  const of = (id: string) => all.filter(d => (id.startsWith('movies') || id === 'upcoming' ? d.kind === 'movie' : id.startsWith('series') ? inSection(d, 'series') : id.startsWith('anime') ? d.anime : true))
  return {
    ...(section === 'movies' && { sagas: FILMS.sagas(all) }),
    enabled: true, spotlight: [all[0]!, ...all.filter(d => !d.available).slice(0, 2), ...all.filter(d => d.available).slice(1, 3), ...all.filter(d => d.titleId === 'saito')].map(d => ({ ...d, logo: d.titleId ? cards.get(d.titleId)?.logo : null })), brands,
    shelves: withSeason(SHELVES.filter(s => s[3].split(' ').includes(section)).map(([id, title, reason], n) => ({ id, title, reason, icon: id === 'plugin:weekend' ? SIGNS.weekend : null, more: id !== 'because', items: [...of(id).slice(n * 2), ...of(id).slice(0, n * 2)].map(d => ({ ...d, reason: null })).map((d, i) => (['for-you', 'anime-season'].includes(id) ? advice.advise(d, i) : d)) })).concat(fresh.map(([id, title, reason], n) => ({ id, title, reason, icon: null, more: true, items: [...all.slice(n), ...all.slice(0, n)].slice(0, 9).map((d, i) => (id === 'again' ? d : advice.advise(d, i + n))) }))).filter(s => s.items.length).map(s => ({ ...s, items: FILMS.shown(s.id, s.items), choices: FILMS.choices(s.id) })), section, all),
  }
}
const LANDS: Record<string, string> = { JP: 'Япония', DK: 'Дания', PT: 'Португалия', ES: 'Испания', NO: 'Норвегия', FR: 'Франция' }
const genreNames = [...new Set(fx.titles.flatMap(t => t.genres))].sort()
/** Каталога хватает на несколько страниц: те же тайтлы с другими номерами */
function explorePage(id: string, q: URLSearchParams): ExplorePage {
  const title = RECAP.title(id) ?? [...SHELVES, ...advice.shelves].find(s => s[0] === id)?.[1] ?? brands.find(b => b.id === id)?.name ?? (id === 'all' ? 'Весь каталог' : notFound())
  const f = readExplore(Object.fromEntries(q))
  const named = (ids: string[]) => ids.map(g => genreNames[Number(g.slice(1))]!)
  const [want, refuse] = [named(f.genres), named(f.withoutGenres)]
  const minutes = (d: DiscoverItem) => [...fx.titles, ...outside].find(t => t.title === d.title)?.runtime ?? 45
  const found = Array.from({ length: 4 }, (_, n) => wide().map(x => ({ ...x.d, id: x.d.id + n * 1000, titleId: n ? null : x.d.titleId, available: !n && x.d.available }))).flat()
    .filter(d => inSection(d, q.get('section')) && inSection(d, q.get('kind')) && (!want.length || want.some(g => d.genres.includes(g))) && !refuse.some(g => d.genres.includes(g))
      && (!f.yearFrom || d.year! >= Number(f.yearFrom)) && (!f.yearTo || d.year! <= Number(f.yearTo)) && (!f.minRating || d.rating! >= Number(f.minRating)) && (!f.minutesFrom || minutes(d) >= Number(f.minutesFrom)) && (!f.minutesTo || minutes(d) <= Number(f.minutesTo))
      && (!f.country || [...fx.titles, ...outside].find(t => t.title === d.title)?.country === LANDS[f.country]) && (!f.status || (d.kind === 'series' && (d.id % 2 === 0) === (f.status === 'ended'))) && (!f.unseen || !d.titleId || !cards.get(d.titleId)?.watched))
  if (id === 'because' && flags.get('explore') === 'new') notFound()
  if (q.get('sort') === 'rating') found.sort((a, b) => b.rating! - a.rating!)
  if (q.get('sort') === 'new') found.sort((a, b) => b.year! - a.year!)
  const page = Number(q.get('page') ?? 1)
  // Как у настоящей: страницы разной длины, вторая пустая
  const parts = [found.slice(0, 14), [], found.slice(14, 54), found.slice(54)]
  while (parts.length > 1 && !parts.at(-1)!.length) parts.pop()
  return { title, items: parts[page - 1] ?? [], page, pages: parts.length, total: found.length }
}
const pause = (ms: number) => new Promise(ok => setTimeout(ok, ms))
const stamp = (s: number) => new Date(s * 1000).toISOString().slice(11, 23)

const ani = anime({ flags, cards, absent, all: () => wide().map(x => x.d) })
const film = cinema({
  cards, absent, flags, img: fx.img, info: id => [...fx.titles, ...outside].find(x => x.id === id), detail, allEpisodes, people, me,
  collectionIds: id => collection(id).ids, collect: (id, titles) => { const x = collection(id); x.ids = [...new Set([...x.ids, ...titles])] },
})
const known = (id: string) => [...circle.friends, ...circle.incoming, ...circle.outgoing, ...circle.away, ...circle.people, nika].find(p => p.id === id)?.name ?? id
const store = storeMock({ flags, me, name: known, part: (id) => { for (const k of ['friends', 'incoming', 'outgoing'] as const) circle[k] = (circle[k] as { id: string }[]).filter(p => p.id !== id) as never } })
type Body = Record<string, never> & { [k: string]: unknown }
const routes: [string, RegExp, (m: string[], q: URLSearchParams, b: Body) => unknown][] = [
  ...store.routes,
  ...agentRoutes,
  ...hubRoutes,
  ...ownAgentRoutes,
  ...appRoutes,
  ...pushRoutes,
  ...adminRoutes({ cards: [...cards.values()], libraries, meId: 'u1' }),
  ...film.routes,
  ...RECAP.routes,
  ...advice.routes,
  ...ani.routes,
  ...lists(flags),
  ...dub.routes,
  ['GET', /^\/auth\/methods$/, () => ({ serverName: 'Кинозал', version: '0.1.0', language: 'ru', oidc: { name: 'daly.rest' }, password: true, ...hubMethods(), ...store.methods, branding: flags.has('brand') ? { loginText: 'Кино у Миры. Напишите в общий чат, если не пускает.', css: '.login { outline: 3px solid rgb(120, 180, 160); }', accentLogo: false } : null })],
  ['GET', /^\/me$/, () => { shut(); if (role === 'guest') throw new ApiFailure(401, 'unauthorized', ''); return me }],
  ['PATCH', /^\/me\/settings$/, (_, __, b) => Object.assign(settings, b)],
  ['GET', /^\/me\/devices$/, () => [{ id: '1', name: 'Chrome, Mac', platform: 'web', current: true, lastSeenAt: ago(0), createdAt: ago(9000) }, { id: '2', name: 'Гостиная', platform: 'tvos', current: false, lastSeenAt: ago(700), createdAt: ago(9000) }]],
  ['GET', /^\/auth\/device\/(.+)$/, () => ({ name: 'Гостиная', platform: 'tvos' })],
  ['GET', /^\/home$/, (_, q) => {
    if (flags.get('empty')) return { spotlight: [], shelves: [] }
    const cont: ContinueItem[] = fx.continueWatching.map((c, i) => { const s = /(\d+) сезон · (\d+)/.exec(c.label); const t = target(c.id); return { title: card(c.id), target: s ? { ...t, state: 'resume', season: Number(s[1]), episode: Number(s[2]), episodeTitle: c.sub, episodeId: `${c.id}-${s[1]}-${s[2]}` } : t, still: fx.img(c.img, 640, 360), updatedAt: ago(i * 700) } })
    return { recap: RECAP.invite(), spotlight: ['northern-light', 'saito', 'ash-desert'].map(id => ({ card: card(id), target: target(id) })), shelves: [{ id: 'continue', kind: 'continue', title: 'Продолжить просмотр', items: cont }, { id: 'list', kind: 'titles', title: 'Мой список', query: 'inList=true', items: [...cards.values()].filter(c => c.inList && !absent.has(c.id)) }, ...fx.shelves.map(s => ({ id: s.id, kind: 'titles', title: s.title, reason: s.reason, query: 'sort=added', items: s.items.map(card) })), ...film.libraryShelves(settings.home?.rows ?? [])].filter(s => q.get('all') || !settings.home?.sections.some(x => x.id === s.id && x.hidden)) } as Home
  }],
  ['GET', /^\/titles$/, (_, q) => catalog(q)],
  ['GET', /^\/genres$/, () => [...new Set(fx.titles.flatMap(t => t.genres))].sort().map(name => ({ name, count: fx.titles.filter(t => t.genres.includes(name)).length }))],
  ['GET', /^\/search$/, (_, q): SearchResult => { const s = (q.get('q') ?? '').toLowerCase(); return { titles: [...cards.values()].filter(c => `${c.title} ${c.originalTitle}`.toLowerCase().includes(s)), episodes: allEpisodes('saito').filter(e => e.title!.toLowerCase().includes(s)).slice(0, 8).map(episode => ({ titleId: 'saito', titleName: 'Станция Сайто', episode })), people: people.filter(p => p.name.toLowerCase().includes(s)) } }],
  ['GET', /^\/people\/(.+)$/, (m) => { const p = people.find(x => x.id === decodeURIComponent(m[1]!)); return { id: m[1], name: p?.name ?? 'Харуто Иноуэ', photo: p?.photo, bio: null, favorite: film.lovedPeople.has(decodeURIComponent(m[1]!)), titles: ['saito', 'kodama-forest', 'bridge-aoi'].map(card) } }],
  ['GET', /^\/titles\/([^/]+)\/recall$/, (m): Recall => { const t = target(m[1]!); return t.recall ? { target: t, episodes: seenBefore(m[1]!, t.episodeId!).filter((e, i) => !i || e.overview).slice(0, 4) } : notFound() }],
  ['GET', /^\/titles\/([^/]+)\/glance$/, async (m): Promise<Glance> => { await pause(250); const d = detail(m[1]!); return { card: card(d.id), target: d.target ?? null, trailer: d.id === 'saito' && flags.get('trailer') !== 'none' ? { url: '/_mock/trailer.mp4', durationMs: 20_000 } : null } }],
  ['GET', /^\/titles\/([^/]+)$/, m => FILMS.more(dub.more(ani.more(film.more(detail(m[1]!)))), 4)],
  ['GET', /^\/titles\/([^/]+)\/episodes$/, (m, q) => episodes(m[1]!, Number(q.get('season') ?? 1)).map(e => ({ ...e, available: e.available && !absent.has(m[1]!), ...(m[1] === 'saito' && [3, 7].includes(e.number) ? { filler: e.number === 3, recap: e.number === 7 } : {}), favorite: film.lovedEpisodes.has(e.id) }))],
  ['GET', /^\/titles\/([^/]+)\/versions$/, m => ({ versions: detail(m[1]!).versions, selection })],
  ['GET', /^\/titles\/([^/]+)\/releases$/, async (m, q) => { await pause(flags.get('releases') === 'slow' ? 60_000 : 900); return releases(m[1]!, Number(q.get('season') ?? 0), Number(q.get('episode')) || null) }],
  ['GET', /^\/admin\/titles\/([^/]+)\/releases$/, async (m, q) => { await pause(900); return manual(m[1]!, Number(q.get('season') ?? 0), Number(q.get('episode')) || null, q.get('q') ?? '') }],
  ['GET', /^\/titles\/([^/]+)\/follow$/, m => follows.get(m[1]!) ?? null],
  ['PUT', /^\/titles\/([^/]+)\/follow$/, (m, _, b) => { const f = { season: null, profileId: null, nextAt: ago(-1), lastResult: null, missing: absent.has(m[1]!) ? Math.max(1, card(m[1]!).episodeCount) : 0, ...follows.get(m[1]!), ...b, ...{ seasons: b.season == null ? [] : [b.season], checkedAt: null } } as unknown as Follow; follows.set(m[1]!, f); return f }],
  ['DELETE', /^\/titles\/([^/]+)\/follow$/, (m) => { follows.delete(m[1]!) }],
  ['POST', /^\/titles\/([^/]+)\/follow\/search$/, async (m) => { await pause(1500); Object.assign(follows.get(m[1]!)!, { checkedAt: ago(0) }); return { taken: [], message: 'Нашли две раздачи, но в обеих нет русской озвучки. Поищем ещё через час.' } }],
  ['GET', /^\/requests$/, (_, q) => seen().filter(x => !q.get('state') || x.state === q.get('state'))],
  ['POST', /^\/requests$/, (_, __, b) => { const x: TitleRequest = { id: `q${Date.now()}`, title: card(b.titleId as unknown as string), user: askers.me, seasons: (b.seasons as unknown as number[]) ?? null, note: (b.note as unknown as string) ?? null, state: 'pending', reason: null, createdAt: ago(0) }; requests = [x, ...requests.filter(y => y.title.id !== x.title.id || y.user.id !== me.id)]; return x }],
  ['POST', /^\/requests\/([^/]+)\/(approve|decline)$/, (m, _, b) => { Object.assign(requests.find(x => x.id === m[1])!, m[2] === 'approve' ? { state: 'approved' } : { state: 'declined', reason: b.reason ?? null }) }],
  ['DELETE', /^\/requests\/(.+)$/, (m) => { requests = requests.filter(x => x.id !== m[1]) }],
  ['GET', /^\/calendar$/, async (_, q) => { await pause(300); return calendar(q.get('from')!, q.get('to')!) }],
  ['GET', /^\/watching$/, async (_, q) => { await pause(flags.get('mine') === 'slow' ? 4000 : 150); if (flags.get('mine') === 'old') notFound(); return flags.get('mine') === 'empty' || flags.get('empty') ? [] : watching(q.get('section'), [...cards.values()], id => episodes(id, 1)) }],
  ['GET', /^\/missing$/, () => missing()],
  ['GET', /^\/admin\/profiles$/, () => profiles],
  ['POST', /^\/admin\/profiles$/, (_, __, b) => { const x = { ...b, id: `p${Date.now()}` } as unknown as QualityProfile; profiles.push(x); return x }],
  ['PATCH', /^\/admin\/profiles\/(.+)$/, (m, _, b) => { if (b.isDefault) for (const x of profiles) x.isDefault = false; return Object.assign(profiles.find(x => x.id === m[1])!, b) }],
  ['DELETE', /^\/admin\/profiles\/(.+)$/, (m) => { profiles.splice(profiles.findIndex(x => x.id === m[1]), 1) }],
  ['GET', /^\/admin\/blocklist$/, () => blocked],
  ['DELETE', /^\/admin\/blocklist$/, () => { blocked = [] }],
  ['DELETE', /^\/admin\/blocklist\/(.+)$/, (m) => { blocked = blocked.filter(x => x.id !== m[1]) }],
  ['GET', /^\/admin\/history$/, (_, q) => events.filter(e => !q.get('titleId') || e.title === card(q.get('titleId')!).title)],
  ['POST', /^\/admin\/indexers\/test$/, async () => { await pause(1200); for (const i of indexers) Object.assign(i, { lastOkAt: ago(0), lastError: null, pausedUntil: null }); return indexers.map(i => ({ id: i.id, name: i.name, ok: true })) }],
  ['GET', /^\/discover$/, async (_, q) => { await pause(700); if (q.get('q') === 'сбой') throw new ApiFailure(502, 'metadata', 'База описаний не ответила'); return { items: outside.map(discovered).filter(d => !d.available && `${d.title} ${d.originalTitle}`.toLowerCase().includes(q.get('q')!.toLowerCase())) } }],
  ['POST', /^\/discover$/, async (_, __, b) => { await pause(900); const t = [...outside, ...fx.titles][((b.id as unknown as number) % 1000) - 1] ?? notFound(); adopt(t); return { id: t.id } }],
  ['GET', /^\/explore$/, async (_, q) => { await pause(flags.get('explore') === 'slow' ? 6000 : 200); return explore(q.get('section') ?? 'all') }],
  ['GET', /^\/explore\/filters$/, (_, q): ExploreFields => ({ genres: genreNames.map((name, i) => ({ id: `g${i}`, name })), countries: q.get('section') === 'anime' ? [] : Object.keys(LANDS), status: q.get('section') !== 'movies' })],
  ...ownShelves({ titles: q => film.select(q), explore: q => explorePage('all', q), old: flags.has('old') }),
  ['GET', /^\/explore\/genres$/, (_, q) => genreNames.map((name, i) => ({ id: `g${i}`, name })).filter(g => wide().some(x => inSection(x.d, q.get('section')) && x.d.genres.includes(g.name)))],
  ...FILMS.routes(() => wide().map(x => x.d)),
  ['GET', /^\/explore\/([^/]+)$/, async (m, q) => { await pause(400); return explorePage(decodeURIComponent(m[1]!), q) }],
  ['GET', /^\/titles\/([^/]+)\/similar$/, m => [...cards.values()].filter(c => c.id !== m[1] && c.anime === card(m[1]!).anime).slice(0, 8)],
  ['PUT', /^\/titles\/([^/]+)\/prefs$/, (m, _, b) => { prefs.set(m[1]!, { ...prefs.get(m[1]!), ...b }); return prefs.get(m[1]!) }],
  ['PUT', /^\/titles\/([^/]+)\/list$/, (m) => { card(m[1]!).inList = true }],
  ['DELETE', /^\/titles\/([^/]+)\/list$/, (m) => { card(m[1]!).inList = false }],
  ['PUT', /^\/titles\/([^/]+)\/watched$/, (m, _, b) => { const w = b.watched as unknown as boolean; for (const e of allEpisodes(m[1]!)) if (b.episodeId ? e.id === b.episodeId : b.season == null || e.season === b.season) { e.watched = w; e.positionMs = 0 } }],
  // Первая серия из раздачи ждёт участников
  ['POST', /^\/playback$/, async (_, __, b) => { if (streamed.has(b.titleId as unknown as string)) await pause(6000); return film.session(session(b as never), b.extraId as unknown as string) }],
  ['GET', /^\/(?:playback|titles)\/(.+)\/torrent$/, () => (flags.get('torrent') === 'slow' ? { peers: 1, downBps: 1024 ** 2, doneBytes: 2e8, sizeBytes: 1.4e9, complete: false } : { peers: 14, downBps: 3.2e6, doneBytes: 2e8, sizeBytes: 1.4e9, complete: false })],
  ['PUT', /^\/versions\/.+\/markers$/, (_, __, b) => (markers = (b.markers as unknown as Marker[]).map((m, i) => ({ ...m, id: `n${Date.now()}${i}`, confidence: 1, verified: true, source: 'manual' })))],
  ['GET', /^\/stats$/, (_, q): Stats => { const n = q.get('period') === 'month' ? 30 : 12; return { watchedMs: 41.4 * 60 * MIN, movies: 6, episodes: 47, titles: 14, streakDays: 5, timeline: Array.from({ length: n }, (_, i) => ({ label: '', date: ago((n - 1 - i) * 1440 * (n === 30 ? 1 : 30)), ms: ((i * 37) % 11) * 18 * MIN })), genres: ['Мистика', 'Драма', 'Фантастика', 'Триллер', 'Повседневность'].map((name, i) => ({ name, ms: (14 - i * 2.6) * 60 * MIN })), hours: Array.from({ length: 7 }, (_, d) => Array.from({ length: 24 }, (_, h) => (h > 17 || (d > 4 && h > 11) ? ((d * 7 + h * 5) % 9) * 10 * MIN : 0))), top: [] } }],
  ['GET', /^\/history$/, (): Page<HistoryItem> => ({ items: ['saito', 'saito', 'red-lipstick', 'northern-light', 'saito'].map((id, i) => ({ id: String(i), title: card(id), episode: card(id).kind === 'series' ? episodes(id, 1)[i]! : null, watchedMs: (8 + i * 7) * MIN, startedAt: ago(100 + i * 620), completed: i % 2 === 1 })), nextCursor: null })],
  ['GET', /^\/libraries$/, () => libraries], ['GET', /^\/admin\/libraries$/, () => libraries],
  ['POST', /^\/admin\/libraries$/, (_, __, b) => { const l = { id: `l${Date.now()}`, enabled: true, titleCount: 0, fileCount: 0, lastScanAt: null, scanning: true, options: libraries[0]?.options, ...b } as unknown as Library; libraries.push(l); return l }],
  ['GET', /^\/admin\/fs$/, (_, q) => { const p = q.get('path') ?? ''; const kids: Record<string, string[]> = { '': ['/media'], '/media': ['/media/anime', '/media/movies', '/media/series'], '/media/anime': ['/media/anime/Saito-eki no Yoru', '/media/anime/Kodama no Mori'] }; return { path: p, parent: p ? p.split('/').slice(0, -1).join('/') : null, dirs: (kids[p] ?? []).map(d => ({ path: d, name: d.split('/').at(-1)! })) } }],
  ['GET', /^\/admin\/files$/, (_, q) => ({ items: q.get('state') === 'unmatched' ? files.filter(f => f.path.toLowerCase().includes((q.get('q') ?? '').toLowerCase())) : [], nextCursor: null })],
  ['GET', /^\/admin\/metadata\/search$/, () => fx.titles.slice(3, 9).map(hit)],
  ['GET', /^\/admin\/studios$/, () => studios], ['GET', /^\/studios$/, () => studios],
  ['GET', /^\/admin\/users$/, () => users],
  ['PUT', /^\/admin\/users\/(.+)\/roles$/, (m, _, b) => Object.assign(users.find(u => u.id === m[1])!, b)],
  ['GET', /^\/admin\/indexers$/, () => [...indexers, ...pluginSources()]],
  ['GET', /^\/admin\/indexers\/presets$/, () => presets],
  ['POST', /^\/admin\/indexers\/preview$/, async (_, __, b) => { await pause(600); return preview(b.kind as unknown as Indexer['kind']) }],
  ['POST', /^\/admin\/indexers\/(.+)\/try$/, async (_, __, b): Promise<SourceReport> => {
    await pause(900)
    const q = String(b.q)
    const visit = (url: string, x: Partial<SourceVisit> = {}): SourceVisit => ({ method: 'GET', url: `https://films.example.org${url}`, status: 200, waitMs: 0, tookMs: 640, bytes: 48_200, cached: false, ...x })
    const base = { ok: true, tookMs: 2140, title: null, queries: [q], steps: [visit(`/search?q=${encodeURIComponent(q)}`), visit(`/search?q=${encodeURIComponent(q)}&page=2`, { waitMs: 240, tookMs: 910 }), visit('/categories', { cached: true })], good: 0, bad: 0, items: [], dropped: [] }
    if (q === 'ошибка') return { ...base, ok: false, error: 'сайт ответил 503', steps: [visit('/search', { status: 503, bytes: 0 })] }
    if (q === 'пусто') return base
    const shown = [...cards.values()].find(c => c.originalTitle)!
    const items = releases(shown.id, 1, null).items.slice(0, 4)
    return { ...base, title: { id: shown.id, name: shown.title, year: shown.year ?? null }, good: items.length, bad: 2, items, dropped: [{ title: 'Тихая гавань (саундтрек) FLAC', why: 'это не видео' }, { title: 'Гавань ветров S01 1080p', why: 'другое название: «Гавань ветров»' }] }
  }],
  ['POST', /^\/admin\/indexers\/(.+)\/test$/, async (m) => { await pause(600); const i = indexers.find(x => x.id === m[1]) ?? pluginSource(m[1]!); Object.assign(i, { lastError: null, lastOkAt: ago(0) }); return { ok: true } }],
  ['POST', /^\/admin\/indexers$/, (_, __, b) => { const i = { hasKey: false, hasCookie: false, ...withLogin(b as unknown as Partial<Indexer>), id: `i${Date.now()}` } as unknown as Indexer; indexers.push(i); return i }],
  ['PATCH', /^\/admin\/indexers\/(.+)$/, (m, _, b) => Object.assign(indexers.find(x => x.id === m[1]) ?? pluginSource(m[1]!), withLogin(b as unknown as Partial<Indexer>))],
  ['DELETE', /^\/admin\/indexers\/(.+)$/, (m) => { indexers.splice(indexers.findIndex(x => x.id === m[1]), 1) }],
  ['PATCH', /^\/admin\/users\/(.+)$/, (m, _, b) => Object.assign(users.find(u => u.id === m[1])!, b)],
  ['GET', /^\/collections$/, (_, q) => collections.map(c => collectionView(c, q.get('title')))],
  ['POST', /^\/collections$/, (_, __, b) => { const c = { id: `c${Date.now()}`, title: String(b.title), shared: !!b.shared, mine: true, ids: [] as string[] }; collections.unshift(c); return collectionView(c) }],
  ['GET', /^\/collections\/([^/]+)$/, (m) => { const c = collection(m[1]!); return { ...collectionView(c), items: c.ids.map(card) } }],
  ['PATCH', /^\/collections\/([^/]+)$/, (m, _, b) => { const c = collection(m[1]!); if (b.title) c.title = String(b.title); if (b.shared != null) c.shared = !!b.shared; if (b.order) c.ids = b.order as unknown as string[]; return collectionView(c) }],
  ['DELETE', /^\/collections\/([^/]+)$/, (m) => { collections = collections.filter(c => c.id !== m[1]) }],
  ['PUT', /^\/collections\/([^/]+)\/titles\/(.+)$/, (m) => { const c = collection(m[1]!); if (!c.ids.includes(m[2]!)) c.ids.push(m[2]!) }],
  ['DELETE', /^\/collections\/([^/]+)\/titles\/(.+)$/, (m) => { const c = collection(m[1]!); c.ids = c.ids.filter(x => x !== m[2]) }],
  ['GET', /^\/notifications$/, () => ({ unread: notices.filter(n => !n.read).length, items: notices })],
  ['POST', /^\/notifications\/read$/, (_, __, b) => { const ids = b.ids as unknown as string[] | undefined; for (const n of notices) if (!ids || ids.includes(n.id)) n.read = true }],
  ['GET', /^\/admin\/webhooks$/, () => webhooks],
  ['POST', /^\/admin\/webhooks\/(.+)\/test$/, async (m) => { await pause(700); webhooks.find(h => h.id === m[1])!.lastError = null; return { ok: true } }],
  ['POST', /^\/admin\/webhooks$/, (_, __, b) => { const h = { chatId: null, lastError: null, ...b, url: new URL(String(b.url)).host, id: `h${Date.now()}` } as unknown as Webhook; webhooks.push(h); return h }],
  ['PATCH', /^\/admin\/webhooks\/(.+)$/, (m, _, b) => Object.assign(webhooks.find(h => h.id === m[1])!, b, b.url && { url: new URL(String(b.url)).host })],
  ['DELETE', /^\/admin\/webhooks\/(.+)$/, (m) => { webhooks = webhooks.filter(h => h.id !== m[1]) }],
  ['GET', /^\/friends$/, () => friendsView()],
  ['GET', /^\/friends\/search$/, (_, q) => circle.people.filter(p => p.name.toLowerCase().includes(String(q.get('q')).toLowerCase()))],
  ['GET', /^\/friends\/([^/]+)$/, (m) => { const f = friendsView().friends.find(f => f.id === m[1]) ?? notFound(); const open = f.id !== 'u5'; return { friend: f, open, recent: open ? ['saito', 'fog-river', 'lamplighter'].map(card) : [], loved: open ? ['fog-river'].map(card) : [] } }],
  ['PUT', /^\/friends\/(.+)$/, (m) => { const ask = circle.incoming.find(p => p.id === m[1]); if (ask) { circle.incoming = circle.incoming.filter(p => p !== ask); circle.friends.push({ ...ask, here: true, online: false }) } const p = circle.people.find(p => p.id === m[1]); if (p) p.relation = ask ? 'friend' : 'outgoing'; return { relation: ask ? 'friend' : 'outgoing' } }],
  ['DELETE', /^\/friends\/(.+)$/, (m) => { for (const k of ['friends', 'incoming', 'outgoing', 'away'] as const) circle[k] = (circle[k] as { id: string }[]).filter(p => p.id !== m[1]) as never }],
  ['POST', /^\/friends\/(.+)\/advice$/, () => {}],
  ['POST', /^\/rooms\/(.+)\/invite$/, () => {}],
  ['GET', /^\/titles\/([^/]+)\/friends$/, (m): TitleFriend[] => (flags.get('empty') || !['saito', 'fog-river'].includes(m[1]!) ? [] : [{ id: 'u3', name: 'Ника', state: m[1] === 'saito' ? 'watching' : 'watched', last: m[1] === 'saito' ? { season: 1, number: 5 } : null, liked: 1, score: 9 }, { id: 'u2', name: 'Лев', state: 'watched', liked: 0, score: 7 }, { id: 'u5', name: 'Вера', state: 'planned', liked: 0 }])],
  ['GET', /^\/gifs$/, () => (flags.get('gifs') ? { api: flags.get('gifs'), who: 'mock', filter: 'medium' } : null)],
  ['GET', /^\/stickers$/, () => memes],
  ['POST', /^\/stickers$/, (_, q, b) => { const f = b as unknown as Blob; const url = URL.createObjectURL(f); const film = f.type.startsWith('video/'); const s: Sticker = { id: `m${++made}`, name: q.get('name') ?? '', imageUrl: film ? '/stickers/boom.png' : url, clipUrl: film ? url : null, width: film ? 16 : 1, height: film ? 9 : 1, mine: true, by: me.name }; memes.unshift(s); return s }],
  ['PATCH', /^\/stickers\/([^/]+)$/, (m, _, b) => { const i = memes.findIndex(s => s.id === m[1]); return memes[i] = { ...memes[i]!, soundIcon: String(b.icon), soundColor: String(b.color), ...(b.name ? { name: String(b.name) } : {}) } }],
  ['POST', /^\/stickers\/([^/]+)\/sound$/, (m, q, b) => { if (!memes.some(s => s.id === m[1])) memes.unshift({ id: `m${++made}`, name: q.get('name') ?? '', imageUrl: `/stickers/${m[1]}.png`, width: 1, height: 1, mine: true, by: me.name }); const i = Math.max(0, memes.findIndex(s => s.id === m[1])); const like = memes.find(s => s.id === q.get('like')); return memes[i] = { ...memes[i]!, soundUrl: like?.soundUrl ?? URL.createObjectURL(b as unknown as Blob), soundIcon: like?.soundIcon ?? q.get('icon'), soundColor: like?.soundColor ?? q.get('color') } }],
  ['DELETE', /^\/stickers\/([^/]+)\/sound$/, (m) => { const i = memes.findIndex(s => s.id === m[1]); return memes[i] = { ...memes[i]!, soundUrl: null, soundIcon: null, soundColor: null } }],
  ['DELETE', /^\/stickers\/([^/]+)$/, (m) => { memes.splice(memes.findIndex(s => s.id === m[1]), 1) }],
  ['GET', /^\/rooms$/, () => [...rooms.values()]],
  ['POST', /^\/rooms$/, (_, __, b) => makeRoom(`r${Date.now()}`, String(b.titleId), b.episodeId as unknown as string, me)],
  ['GET', /^\/rooms\/(.+)$/, m => rooms.get(m[1]!) ?? notFound()],
  ['DELETE', /^\/rooms\/(.+)$/, (m) => { rooms.delete(m[1]!); lines.get(m[1]!)?.close() }],
  ...peoplePluginRoutes([...cards.values()]), ...morePluginRoutes([...cards.values()]),
  ...pluginRoutes(versions, { builtin, withIcon }),
  ['POST', /^\/versions\/([^/]+)\/subtitles$/, async (m, q, b) => { await pause(500); if (!(b as unknown instanceof Blob)) throw new ApiFailure(400, 'bad', 'Нужен файл'); const s: SubtitleTrack = { id: `s${Date.now()}`, lang: q.get('lang'), langName: 'Русский', title: q.get('title'), format: 'srt', forced: false, sdh: false, external: true, default: false, uploaded: true, offsetMs: 0 }; versions.find(v => v.id === m[1])!.subtitles.push(s); return s }],
  ['DELETE', /^\/subtitles\/(.+)$/, (m) => { for (const v of versions) { const i = v.subtitles.findIndex(s => s.id === m[1]); if (i >= 0) v.subtitles.splice(i, 1) } }],
  ['PUT', /^\/versions\/.+\/subtitle-offset$/, (_, __, b) => { for (const v of versions) for (const s of v.subtitles) if (s.id === b.trackId as unknown as string) s.offsetMs = Number(b.ms) }],
  ['DELETE', /^\/admin\/cache$/, () => { cacheUsed = 0 }],
  ['GET', /^\/admin\/jobs$/, () => ({ queued: 128, running: [{ id: 'j1', kind: 'markers', label: 'Ищем опенинги: Станция Сайто, 2 сезон', state: 'running', progress: 0.42 }, { id: 'j4', kind: 'upscale', label: 'Готовим 4K: Станция Сайто, S2E4', state: 'running', progress: 0.18, waiting: true }, { id: 'j2', kind: 'metadata', label: 'Описание: Последний вагон', state: 'running', startedAt: ago(2) }], failed: [{ id: 'j3', kind: 'probe', label: 'film_final_2.avi', state: 'failed', error: 'Файл обрывается на 12-й минуте' }] })],
  ['DELETE', /^\/admin\/jobs\/(.+)$/, () => {}],
  ['GET', /^\/admin\/upscale$/, () => ({ ...ready4k })],
  ['GET', /^\/admin\/upscale\/estimate$/, async (_, q) => { await pause(900); return { ms: ready4k.todo * (q.get('net')?.startsWith('max') ? 150 : 62) * MIN, sizeBytes: ready4k.todo * 2.6e9, freeBytes: 1.7e12, enough: true } }],
  ['POST', /^\/admin\/upscale$/, () => { ready4k.queued += ready4k.todo; ready4k.todo = 0; return { ...ready4k } }],
  ['DELETE', /^\/admin\/upscale$/, () => { ready4k.todo += ready4k.queued; ready4k.queued = 0; return { ...ready4k } }],
  ['DELETE', /^\/admin\/upscale\/ready$/, () => { ready4k.todo += ready4k.ready; ready4k.ready = ready4k.readyBytes = 0; return { ...ready4k } }],
  ['GET', /^\/admin\/upscale\/titles$/, () => (ready4k.ready || ready4k.queued ? [{ titleId: 't1', title: 'Станция Сайто', ready: ready4k.ready, readyBytes: ready4k.readyBytes, queued: ready4k.queued }] : [])],
  ['GET', /^\/admin\/system$/, (): SystemInfo => ({ apps: { dir: '/data/apps', items: appFiles, releases: flags.get('apps') === 'files' ? null : 'example/cinema' }, update: flags.has('newer') ? { version: '1.3.0', url: 'https://example.org/releases/v1.3.0', publishedAt: ago(300) } : null, version: '0.1.0', uptimeMs: 3200 * MIN, ffmpeg: '8.0.1', hwaccel: { active: 'videotoolbox', available: ['videotoolbox'] }, counts: { titles: 323, movies: 212, series: 111, episodes: 2840, files: 3365 }, storage: [{ path: '/media', totalBytes: 8e12, freeBytes: 1.7e12 }, { path: '/data', totalBytes: 5e11, freeBytes: 3.1e11 }], cache: { usedBytes: cacheUsed, limitBytes: server.cacheLimitGb * 1024 ** 3 }, sessions: [{ id: '1', user: 'Ника', title: 'Ночной город', episode: '3×02', mode: 'hls', decision: { video: 'copy', audio: 'transcode' }, positionMs: 12 * MIN, durationMs: 48 * MIN, platform: 'tvos' }] })],
  ['GET', /^\/admin\/settings$/, () => ({ ...server, ...(flags.get('admin') === 'old' ? {} : moreSettings) })],
  ['PATCH', /^\/admin\/settings$/, (_, __, b) => {
    // Вложенное правится частично, как на сервере
    for (const [k, v] of Object.entries(b as Record<string, unknown>)) {
      if (k in moreSettings || k === 'setupHidden') Object.assign(moreSettings, { [k]: v && typeof v === 'object' ? { ...moreSettings[k as 'playback'], ...v } : v })
      else server = { ...server, [k]: v }
    }
    return { ...server, ...moreSettings }
  }],
  ['GET', /^\/downloads$/, () => (flags.get('empty') ? [] : downloads)],
  ['POST', /^\/downloads\/inspect$/, () => ({ name: 'Kiri no Sakura — 1 сезон', infoHash: 'x', files: downloads.find(d => d.files.length)!.files })],
  ['POST', /^\/downloads$/, (_, __, b) => startDownload(b as unknown as DownloadRequest)],
  ['POST', /^\/downloads\/(.+)\/keep$/, (m) => { Object.assign(downloads.find(d => d.id === m[1])!, { keep: true, state: 'downloading' }) }],
  ['POST', /^\/downloads\/(.+)\/block$/, (m) => { const i = downloads.findIndex(d => d.id === m[1]); blocked = [{ id: `b${Date.now()}`, name: downloads[i]!.name, reason: 'Убрали вручную', at: ago(0) }, ...blocked]; downloads.splice(i, 1) }],
  ['DELETE', /^\/downloads\/(.+)$/, (m) => { downloads.splice(downloads.findIndex(d => d.id === m[1]), 1) }],
  ['POST', /^\/downloads\/(.+)\/(pause|resume)$/, (m) => { downloads.find(d => d.id === m[1])!.state = m[2] === 'pause' ? 'paused' : 'downloading' }],
  ['GET', /^\/releases$/, (): { items: Release[], failed: { indexer: string, error: string }[] } => ({ items: [1, 2, 3].map(i => ({ id: String(i), title: `Saito-eki no Yoru S0${i} 1080p BluRay x265 [Jaskier, AniLibria]`, indexer: 'Internet Archive', sizeBytes: i * 9e9, seeders: 40 - i * 11, publishedAt: ago(i * 9000), height: 1080, codec: 'hevc', langs: ['ru', 'ja'], studios: ['Jaskier', 'AniLibria'], source: 'magnet:?xt=urn:btih:0' })), failed: [{ indexer: 'Домашняя лента', error: 'Не отвечает' }] })],
]

// ─── Подборки, уведомления, вебхуки ───
type Shelf = { id: string, title: string, shared: boolean, mine: boolean, ids: string[] }
let collections: Shelf[] = flags.get('empty') ? [] : [
  { id: 'c1', title: 'На дождливый вечер', shared: false, mine: true, ids: ['fog-river', 'saito', 'northern-light', 'red-lipstick'] },
  { id: 'c2', title: 'Смотрим всей семьёй', shared: true, mine: true, ids: fx.titles.slice(4, 11).map(t => t.id) },
  { id: 'c3', title: 'Поезда и вокзалы', shared: true, mine: false, ids: ['saito', ...fx.titles.slice(8, 10).map(t => t.id)] },
]
const collection = (id: string) => collections.find(c => c.id === id) ?? notFound()
const collectionView = (c: Shelf, title?: string | null): Collection => ({ id: c.id, title: c.title, shared: c.shared, mine: c.mine, count: c.ids.length, posters: c.ids.slice(0, 4).map(i => card(i).poster!).filter(Boolean), ...(title && { has: c.ids.includes(title) }) })
const notices: Notice[] = flags.get('empty') ? [] : [
  { id: 'n1', kind: 'episode', title: 'Станция Сайто', text: '2 сезон, 8 серия: уже можно смотреть', href: '/title/saito', image: card('saito').poster!, at: ago(12), read: false },
  { id: 'n2', kind: 'request', title: 'Лев просит «Фонарщик с Верхней улицы»', text: '1 сезон', href: '/requests', image: card('lamplighter').poster!, at: ago(95), read: false },
  { id: 'n3', kind: 'problem', title: 'Мало места на диске', text: 'На /data осталось 8 ГБ', href: '/admin/system', image: null, at: ago(600), read: true },
  { id: 'n4', kind: 'available', title: 'Река в тумане', text: 'Фильм, который вы просили, уже на сервере', href: '/title/fog-river', image: card('fog-river').poster!, at: ago(3000), read: true },
]
let webhooks: Webhook[] = [
  { id: 'h1', name: 'Общий канал', url: 'hooks.example.org', format: 'discord', chatId: null, events: ['episode', 'available'], enabled: true, lastError: null },
  { id: 'h2', name: 'Дом', url: 'home.example.org', format: 'json', chatId: null, events: ['problem'], enabled: true, lastError: 'Адрес ответил 502, попробуем ещё раз' },
]

// ─── Друзья ───
const circle = {
  friends: [
    { id: 'u2', name: 'Лев', since: ago(9000), here: true, online: true },
    { id: 'u5', name: 'Вера', since: ago(9000), here: true, online: false, lastSeenAt: ago(130) },
    { id: 'u6', name: 'Оскар', since: ago(9000), here: false, online: false },
  ] as Friend[],
  away: [{ id: 'x1', name: 'Тая', since: ago(9000) }] as FriendBrief[],
  incoming: [{ id: 'u7', name: 'Ян', since: ago(40) }] as FriendBrief[],
  outgoing: [{ id: 'u8', name: 'Соня', since: ago(4000) }] as FriendBrief[],
  people: [{ id: 'u9', name: 'Савва', relation: 'none' }, { id: 'u8', name: 'Соня', relation: 'outgoing' }, { id: 'u2', name: 'Лев', relation: 'friend' }] as FoundPerson[],
}
function friendsView(): FriendsView {
  if (flags.get('empty')) return { shared: 'off', friends: [], away: [], incoming: [], outgoing: [] }
  const r = rooms.get('r1')
  const watching: Friend = { id: 'u3', name: 'Ника', since: ago(9000), here: true, online: true, watching: { title: card('saito'), episode: 'S1E5', roomId: r?.id ?? null } }
  return { shared: (flags.get('friends') as FriendsView['shared'] | null) ?? 'on', provider: 'daly.rest', link: 'https://example.org/friends/demo', friends: [...circle.friends, watching], away: circle.away, incoming: circle.incoming, outgoing: circle.outgoing }
}

// ─── Комната: второй участник живёт прямо здесь, часы сервера спешат на 7 секунд ───
const SKEW = 7000
const nika = { id: 'u3', name: 'Ника' }
const rooms = new Map<string, Room>()
const lines = new Map<string, Socket>()
const memes: Sticker[] = []
let made = 0
const talks: RoomLine[] = flags.get('empty') ? [] : [[nika, 'Я уже заварила чай'], [nika, 'Включай, как будешь готова'], [me, 'Минуту, ищу плед']].map(([by, text], n) => ({ id: String(n).padStart(20, '0'), by: (by as typeof nika).id, name: (by as typeof nika).name, text: text as string, at: ago(5 - n) }))
const serverNow = () => new Date(Date.now() + SKEW).toISOString()
function makeRoom(id: string, titleId: string, episodeId: string | undefined, host: { id: string, name: string }): Room {
  const r: Room = { id, title: card(titleId), episode: allEpisodes(titleId).find(e => e.id === episodeId) ?? null, host: { id: host.id, name: host.name }, people: [{ ...nika, ready: true }], state: 'paused', positionMs: 0, at: serverNow(), rate: 1 }
  rooms.set(id, r)
  return r
}
if (!flags.get('empty')) Object.assign(makeRoom('r1', 'saito', target('saito').episodeId!, nika), { state: 'playing', positionMs: 300_000 })
export function socket(path: string): Socket {
  if (path === '/me/live') return film.socket()
  const id = path.split('/')[2]!
  const mode = flags.get('together')
  const s: Socket = { readyState: 0, onopen: null, onclose: null, onmessage: null, send: raw => setTimeout(hear, 30, JSON.parse(raw as string) as RoomSay), close: () => { if (s.readyState !== 3) { Object.assign(s, { readyState: 3 }); setTimeout(() => s.onclose?.call(s as WebSocket, new CloseEvent('close')), 10) } } }
  const tell = (m: RoomHear) => setTimeout(() => { if (s.readyState === 1) s.onmessage?.call(s as WebSocket, new MessageEvent('message', { data: JSON.stringify(m) })) }, 30)
  const talk = (by: { id: string, name: string }, text: string) => { const l: RoomLine = { id: String(Date.now()).padStart(20, '0'), by: by.id, name: by.name, text, at: serverNow() }; talks.push(l); tell({ type: 'chat', messages: [l] }) }
  const share = () => tell({ type: 'room', room: rooms.get(id)! })
  const place = (r: Room) => (r.state === 'playing' ? r.positionMs + (Date.now() + SKEW - Date.parse(r.at)) * r.rate : r.positionMs)
  /** Кто-то не готов — стоим и продолжаем сами, когда все на месте */
  let held = false
  function gather(r: Room) {
    const all = r.people.every(p => p.ready)
    if (!all && r.state === 'playing') { Object.assign(r, { positionMs: place(r), at: serverNow(), state: 'paused' }); held = true }
    else if (all && held) { Object.assign(r, { at: serverNow(), state: 'playing' }); held = false }
  }
  function hear(m: RoomSay) {
    const r = rooms.get(id)
    if (!r || s.readyState !== 1) return
    if (m.type === 'ping') { tell({ type: 'pong', t: m.t, now: Date.now() + SKEW }); return }
    if (m.type === 'chat') { talk(me, m.text); setTimeout(() => { talk(nika, 'Ага, я тоже это заметила'); tell({ type: 'react', by: nika.id, emoji: '😂' }) }, 1500); return }
    if (m.type === 'sticker') { const own = memes.find(s => s.id === m.sticker); tell({ type: 'sticker', id: crypto.randomUUID(), by: me.id, name: me.name, sticker: own ?? { id: m.sticker, name: '', imageUrl: /^[a-z]+$/.test(m.sticker) ? `/stickers/${m.sticker}.png` : null, width: 1, height: 1, mine: false }, x: m.x, y: m.y, size: m.size, angle: m.angle }); return }
    if (m.type === 'gif') { tell({ type: 'sticker', id: crypto.randomUUID(), by: me.id, name: me.name, sticker: { ...m.gif, id: m.gif.url, imageUrl: m.gif.url, clipUrl: m.gif.clip, soundUrl: memes.find(s => s.id === m.gif.voice)?.soundUrl, mine: false }, x: m.x, y: m.y, size: m.size, angle: m.angle }); return }
    if (m.type === 'react') { tell({ type: 'react', by: me.id, emoji: m.emoji }); return }
    if (m.type === 'ready') r.people.find(p => p.id === me.id)!.ready = m.ready
    else if (m.type === 'episode') { r.people.find(p => p.id === me.id)!.ready = false; r.state = 'playing'; Object.assign(r, { episode: allEpisodes(r.title.id).find(e => e.id === m.episodeId) ?? r.episode, positionMs: 0, at: serverNow() }) }
    else if (m.type === 'rate') Object.assign(r, { positionMs: place(r), at: serverNow(), rate: m.rate, rateBy: me.id })
    else if (m.type === 'audio') { const x = versions.flatMap(v => v.audio).find(x => x.id === m.audioTrackId); if (x) r.audio = { id: x.id, lang: x.lang ?? null, studio: x.studio ?? null, dubType: x.dubType, by: me.name } }
    else { Object.assign(r, { positionMs: m.positionMs, at: serverNow(), ...(m.type !== 'seek' && { state: m.type === 'play' ? 'playing' : 'paused' }) }); held = false }
    gather(r)
    share()
  }
  setTimeout(() => {
    const r = rooms.get(id)
    if (!r) { s.close(); return }
    Object.assign(s, { readyState: 1 })
    if (!r.people.some(p => p.id === me.id)) r.people.push({ id: me.id, name: me.name, avatarUrl: null, ready: false })
    s.onopen?.call(s as WebSocket, new Event('open'))
    lines.set(id, s)
    gather(r)
    share()
    tell({ type: 'chat', messages: talks })
    if (mode === 'chat') setTimeout(() => { talk(nika, 'Смотри, сейчас будет та самая сцена'); tell({ type: 'react', by: nika.id, emoji: '🔥' }) }, 3000)
    if (mode === 'wait') setTimeout(() => { r.people[0]!.ready = false; gather(r); share() }, 2500)
    if (mode === 'close') setTimeout(() => { rooms.delete(id); s.close() }, 4000)
    if (mode === 'drop') setTimeout(() => s.close(), 4000)
  }, 60)
  return s
}

/** SSE: живой поиск раздач и тайтлов */
export const stream = liveStream({
  old: flags.has('old'), mode: flags.get('releases'), releases: (id, q) => releases(id, Number(q.get('season') ?? 0), Number(q.get('episode')) || null).items,
  discover: q => outside.map(discovered).filter(d => `${d.title} ${d.originalTitle}`.toLowerCase().includes(q)),
})

export async function handle(method: string, path: string, query: URLSearchParams, body: unknown): Promise<unknown> {
  await new Promise(r => setTimeout(r, 60))
  for (const [m, re, fn] of routes) {
    const hit = m === method && re.exec(path)
    // Как по сети: тело доходит копией, без реактивных обёрток
    if (hit) return structuredClone(await fn([...hit], query, (body?.constructor === Object || Array.isArray(body) ? JSON.parse(JSON.stringify(body)) : body ?? {}) as Body))
  }
  if (method === 'GET') { console.warn('мок: нет ответа на', path); notFound() }
  return undefined
}
