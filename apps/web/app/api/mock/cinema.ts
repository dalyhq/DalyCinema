// Моки раздела «Кинотеатр»: каталог с фильтрами, любимое, плейлисты, очередь, правка описаний, пульт.
// Флаги: ?old=1 — сервер старше сайта (новых адресов нет), ?shuffle не нужен
import { SIGNS } from './live'
import type { AdminBulkAction, BulkAction, BulkDone, Chapter, DeviceCommand, Episode, Facets, Favorites, ImageKind, ImageOffer, LiveHear, Page, Person, PlaybackSession, PlayerDevice, Playlist, PlaylistAdd, PlaylistDetail, PlaylistItem, QueueFrom, TitleCard, TitleDetail, TitleEdit, Version } from '../types'
import { ApiFailure, type Socket } from '../client'

interface Ctx {
  cards: Map<string, TitleCard>
  absent: Set<string>
  flags: URLSearchParams
  img: (id: number, w?: number, h?: number) => string
  info: (id: string) => { country: string, studio?: string, native?: string } | undefined
  detail: (id: string) => TitleDetail
  allEpisodes: (id: string) => Episode[]
  people: Person[]
  me: { id: string, name: string, roles: string[] }
  collectionIds: (id: string) => string[]
  collect: (id: string, titles: string[]) => void
}
type Body = Record<string, unknown>
// Тела у запросов разные, каждый маршрут описывает своё
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]
const MIN = 60_000
const hash = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7)
const missing = (): never => { throw new ApiFailure(404, 'not_found', 'Не найдено') }

export function cinema(c: Ctx) {
  const old = c.flags.has('old')
  const card = (id: string) => c.cards.get(id) ?? missing()
  const lang = { ru: 'Русский', en: 'Английский', ja: 'Японский', uk: 'Украинский' } as Record<string, string>
  const TAGS = ['поезда', 'зимний вечер', 'медленное кино', 'по книге', 'один герой', 'море']
  const STUDIOS = ['Северная линия', 'Kawa Pictures', 'Studio Minato', 'Дом на холме']
  const edits = new Map<string, Partial<TitleEdit>>()
  /** Того, чего нет в макетах, — выдуманное, но всегда одно и то же */
  const extra = (x: TitleCard) => {
    const h = hash(x.id)
    const info = c.info(x.id)
    return {
      countries: (edits.get(x.id)?.countries ?? [info?.country ?? 'Япония']), studios: edits.get(x.id)?.studios ?? [info?.studio ?? STUDIOS[h % 4]!], tags: edits.get(x.id)?.tags ?? TAGS.filter((_, i) => (h >> i) & 1),
      res: (x.height ?? 0) >= 2000 ? '4k' : (x.height ?? 0) >= 1000 ? '1080' : x.height ? '720' : 'sd', hdr: h % 3 === 0, audio: x.anime ? ['ru', 'ja'] : h % 2 ? ['ru', 'en'] : ['ru', 'uk', 'en'], subs: x.hasSubs ? ['ru', 'en'] : ['en'],
      dub: x.hasDub ? [['st1', 'st2', 'st3'][h % 3]!] : [], ended: h % 4 !== 0, plays: h % 40, size: (h % 60) * 1e9, critic: 5 + (h % 45) / 10, library: x.kind === 'movie' ? 'l1' : x.anime ? 'l3' : 'l2', started: c.allEpisodes(x.id).some(e => e.watched || e.positionMs), letter: /^[a-zа-яё]/i.test(x.title) ? x.title[0]!.toUpperCase() : '#',
    }
  }
  const list = (q: URLSearchParams, k: string) => (q.get(k) ?? '').split(',').filter(Boolean).map(v => v.replaceAll('%2C', ','))
  const some = (want: string[], have: (string | null | undefined)[]) => !want.length || want.some(w => have.includes(w))
  function select(q: URLSearchParams, but = ''): TitleCard[] {
    const g = (k: string) => (k === but ? '' : q.get(k) ?? '')
    const l = (k: string) => (k === but ? [] : list(q, k))
    const flag = (k: string) => g(k) === 'true'
    return [...c.cards.values()].filter((x) => {
      const e = extra(x)
      return (!g('kind') || x.kind === g('kind')) && (!g('anime') || x.anime === flag('anime')) && (!g('inList') || x.inList === flag('inList')) && (!g('watched') || x.watched === flag('watched')) && (!g('q') || x.title.toLowerCase().includes(g('q').toLowerCase()))
        && some(l('genres'), x.genres) && !l('withoutGenres').some(w => x.genres.includes(w)) && (!flag('dubbed') || x.hasDub) && (!g('minutesFrom') || (x.runtimeMs ?? 0) >= Number(g('minutesFrom')) * 60_000) && (!g('minutesTo') || (x.runtimeMs ?? 0) <= Number(g('minutesTo')) * 60_000) && some(l('studios'), e.studios) && some(l('countries'), e.countries) && some(l('tags'), e.tags) && some(l('ageRatings'), [x.ageRating]) && some(l('resolution'), [e.res]) && some(l('audioLang'), e.audio) && some(l('subLang'), e.subs) && some(l('dub'), e.dub)
        && (!g('yearFrom') || x.year! >= Number(g('yearFrom'))) && (!g('yearTo') || x.year! <= Number(g('yearTo'))) && (!flag('hdr') || e.hdr) && (!g('status') || e.ended === (g('status') === 'ended')) && (!flag('liked') || x.liked === 1)
        && (!flag('unplayed') || (!x.watched && !e.started)) && (!flag('inProgress') || (!x.watched && e.started)) && (!g('minRating') || x.rating! >= Number(g('minRating'))) && (!g('library') || e.library === g('library')) && (!g('letter') || e.letter === g('letter'))
    })
  }
  function sorted(q: URLSearchParams) {
    const by: Record<string, (a: TitleCard) => number | string> = {
      title: a => a.title, year: a => a.year ?? 0, released: a => a.year ?? 0, rating: a => a.rating ?? 0, added: a => a.addedAt, runtime: a => a.runtimeMs ?? 0, size: a => extra(a).size, plays: a => extra(a).plays, played: a => extra(a).plays, critic: a => extra(a).critic,
    }
    const key = by[q.get('sort') ?? 'added']
    const out = select(q)
    if (key) out.sort((a, b) => { const x = key(a), y = key(b); return typeof x === 'string' ? x.localeCompare(y as string, 'ru') : x - (y as number) })
    return (q.get('order') ?? 'desc') === 'desc' && key ? out.reverse() : out
  }
  function facets(q: URLSearchParams): Facets {
    const count = (k: string, of: (x: TitleCard) => (string | null | undefined)[], name = (v: string) => v) => {
      const n = new Map<string, number>()
      for (const x of select(q, k)) for (const v of of(x)) if (v) n.set(v, (n.get(v) ?? 0) + 1)
      return [...n].map(([v, count]) => ({ value: v.replaceAll(',', '%2C'), name: name(v), count })).sort((a, b) => b.count - a.count || a.name.localeCompare(b.name))
    }
    const y = [...c.cards.values()].map(x => x.year!).filter(Boolean)
    const st: Record<string, string> = { st1: 'Jaskier', st2: 'AniLibria', st3: 'StudioBand' }
    return {
      genres: count('genres', x => x.genres), studios: count('studios', x => extra(x).studios), countries: count('countries', x => extra(x).countries), tags: count('tags', x => extra(x).tags), ageRatings: count('ageRatings', x => [x.ageRating]), resolutions: count('resolution', x => [extra(x).res]),
      audioLangs: count('audioLang', x => extra(x).audio, v => lang[v]!), subLangs: count('subLang', x => extra(x).subs, v => lang[v]!), dubs: count('dub', x => extra(x).dub, v => st[v]!), years: y.length ? { min: Math.min(...y), max: Math.max(...y) } : null, letters: [...new Set(select(q, 'letter').map(x => extra(x).letter))].sort(),
    }
  }

  // ─── Любимое ───
  const lovedEpisodes = new Set<string>(['saito-2-7'])
  const lovedPeople = new Set<string>(c.people.slice(0, 2).map(p => p.id))
  for (const id of ['saito', 'northern-light']) if (c.cards.has(id)) c.cards.get(id)!.liked = 1
  const favorites = (): Favorites => (c.flags.get('empty') ? { titles: [], episodes: [], people: [] } : {
    titles: [...c.cards.values()].filter(x => x.liked === 1),
    episodes: [...lovedEpisodes].flatMap((id) => { const t = id.replace(/-\d+-\d+$/, ''); const e = c.allEpisodes(t).find(x => x.id === id); return e ? [{ titleId: t, titleName: card(t).title, episode: { ...e, favorite: true } }] : [] }),
    people: c.people.filter(p => lovedPeople.has(p.id)),
  })

  // ─── Плейлисты ───
  let key = 0
  function item(titleId: string, e?: Episode | null): PlaylistItem {
    const t = card(titleId)
    return { key: `k${key++}`, titleId, episodeId: e?.id ?? null, name: t.title, note: e ? `S${e.season}E${e.number} · ${e.title}` : null, still: e?.still ?? t.backdrop, durationMs: e?.durationMs ?? t.runtimeMs, positionMs: e?.positionMs ?? 0, watched: e?.watched ?? t.watched, available: e?.available ?? !c.absent.has(titleId) }
  }
  const unfold = (a: PlaylistAdd): PlaylistItem[] => {
    if ('season' in a) return c.allEpisodes(a.season.titleId).filter(e => e.season === a.season.number).map(e => item(a.season.titleId, e))
    if ('episodeId' in a) { const t = a.episodeId.replace(/-\d+-\d+$/, ''); return [item(t, c.allEpisodes(t).find(e => e.id === a.episodeId))] }
    return card(a.titleId).kind === 'movie' ? [item(a.titleId)] : c.allEpisodes(a.titleId).map(e => item(a.titleId, e))
  }
  type List = Omit<PlaylistDetail, 'count' | 'durationMs' | 'posters'>
  const ids = [...c.cards.keys()].filter(id => !c.absent.has(id))
  const movies = ids.filter(id => card(id).kind === 'movie')
  let lists: List[] = c.flags.get('empty') ? [] : [
    { id: 'pl1', title: 'Поезда на ночь', description: 'По серии перед сном', mine: true, canEdit: true, shared: false, editors: [], items: [...c.allEpisodes('saito').filter(e => e.season === 2).slice(4, 9).map(e => item('saito', e)), ...movies.slice(0, 2).map(id => item(id))] },
    { id: 'pl2', title: 'Кино на выходные', description: null, mine: true, canEdit: true, shared: true, editors: [{ id: 'u3', name: 'Ника' }], items: movies.map(id => item(id)) },
    { id: 'pl3', title: 'Что показать Льву', description: 'Собираем вместе', mine: false, canEdit: true, shared: true, editors: [{ id: 'u1', name: 'Мира' }], items: movies.slice(1, 4).map(id => item(id)) },
  ]
  const view = ({ items, ...p }: List): Playlist => ({ ...p, count: items.length, durationMs: items.reduce((n, i) => n + (i.durationMs ?? 0), 0), posters: [...new Set(items.map(i => card(i.titleId).poster!))].filter(Boolean).slice(0, 4) })
  const pl = (id: string) => lists.find(x => x.id === id) ?? missing()
  function queue(from: QueueFrom): PlaylistItem[] {
    let out = from.playlistId ? pl(from.playlistId).items : from.collectionId ? c.collectionIds(from.collectionId).flatMap(id => (card(id).kind === 'movie' ? [item(id)] : [item(id, c.allEpisodes(id).find(e => !e.watched) ?? c.allEpisodes(id)[0])])) : from.titleId ? unfold(from.season ? { season: { titleId: from.titleId, number: from.season } } : { titleId: from.titleId }) : ids.slice(0, 20).flatMap(id => unfold({ titleId: id }).slice(0, 1))
    out = out.filter(i => i.available)
    if (from.shuffle) out = out.map((i, n) => ({ i, r: Math.sin(n * 97 + Date.now() % 1000) })).sort((a, b) => a.r - b.r).map(x => x.i)
    return out
  }

  // ─── Несколько сразу ───
  function bulk(b: { ids: string[], action: BulkAction | AdminBulkAction, value?: string | string[] }): BulkDone {
    const skipped: BulkDone['skipped'] = []
    for (const id of b.ids) {
      const x = c.cards.get(id)
      if (!x) { skipped.push({ id, reason: 'Уже нет' }); continue }
      if (b.action === 'list') x.inList = true
      if (b.action === 'unlist') x.inList = false
      if (b.action === 'watched' || b.action === 'unwatched') x.watched = b.action === 'watched'
      if (b.action === 'delete') c.cards.delete(id)
      if (b.action === 'addTags') edits.set(id, { ...edits.get(id), tags: [...new Set([...extra(x).tags, ...[b.value ?? []].flat()])] })
    }
    if (b.action === 'collection') c.collect(String(b.value), b.ids)
    if (b.action === 'playlist') pl(String(b.value)).items.push(...b.ids.flatMap(titleId => unfold({ titleId })))
    return { done: b.ids.length - skipped.length, skipped }
  }

  // ─── Правка ───
  const text = (name: string, serif: boolean) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${name.length * 62} 110" width="${name.length * 62}" height="110"><text x="4" y="80" font-family="${serif ? 'Georgia, serif' : 'Futura, Arial, sans-serif'}" font-size="68" font-weight="700" letter-spacing="${serif ? -1 : 2}" fill="#fff">${name}</text></svg>`)}`
  const logos = new Set(['northern-light', 'saito', 'height'])
  const images = new Map<string, Partial<Record<ImageKind, string | null>>>()
  const logoOf = (id: string) => (images.get(id)?.logo !== undefined ? images.get(id)!.logo : logos.has(id) ? text(card(id).title.toUpperCase(), id !== 'height') : null)
  for (const id of logos) if (c.cards.has(id)) c.cards.get(id)!.logo = logoOf(id)
  function edit(id: string): TitleEdit {
    const d = c.detail(id)
    const e = extra(d)
    const own = edits.get(id)
    return {
      title: d.title, originalTitle: d.originalTitle ?? null, nativeTitle: d.nativeTitle ?? null, sortTitle: null, tagline: 'Следующая станция — та, которой нет', overview: d.overview ?? null, year: d.year ?? null, endYear: null, releaseDate: `${d.year}-04-12`, rating: d.rating ?? null, ageRating: d.ageRating ?? null, status: e.ended ? 'ended' : 'continuing',
      genres: d.genres, anime: d.anime, tags: e.tags, studios: e.studios, countries: e.countries, people: [...d.cast.slice(0, 6), ...d.crew].map(p => ({ name: p.name, job: p.job, role: p.role ?? null })), externalIds: { tmdb: '104331', imdb: 'tt0000001' }, ...own,
      images: { poster: d.poster ?? null, backdrop: d.backdrop ?? null, logo: logoOf(id) ?? null }, locked: own?.locked ?? ['overview'],
    }
  }
  function save(id: string, b: Partial<TitleEdit> & { unlock?: string[] }) {
    const { unlock = [], ...rest } = b
    const was = edit(id)
    edits.set(id, { ...edits.get(id), ...rest, locked: [...new Set([...was.locked, ...Object.keys(rest)])].filter(k => !unlock.includes(k)) })
    const x = card(id)
    for (const k of ['title', 'originalTitle', 'year', 'rating', 'ageRating', 'overview', 'genres'] as const) if (k in rest) Object.assign(x, { [k]: rest[k] })
    return edit(id)
  }
  const offers = (id: string, kind: ImageKind): ImageOffer[] => (kind === 'logo'
    ? [true, false].map((s, i) => ({ url: text(card(id).title.toUpperCase(), s), width: 800, height: 110, lang: 'ru', rating: 8 - i, source: 'TMDB' }))
    : [1015, 1016, 1018, 1022, 1036, 1039, 1043, 1044, 1047, 1050].map((n, i) => (kind === 'poster' ? { url: c.img(n, 600, 900), width: 2000, height: 3000, lang: i % 3 ? 'ru' : null, rating: 8.4 - i / 5, source: i % 4 ? 'TMDB' : 'AniList' } : { url: c.img(n, 1280, 720), width: 3840, height: 2160, lang: null, rating: 8.4 - i / 5, source: 'TMDB' })))
  function image(id: string, kind: ImageKind, url: string | null) {
    images.set(id, { ...images.get(id), [kind]: url })
    const x = card(id)
    if (kind === 'logo') x.logo = url
    else if (url) x[kind] = url
    const own = edits.get(id)
    const lock = new Set([...(own?.locked ?? edit(id).locked)])
    if (url) lock.add(`images.${kind}`)
    else lock.delete(`images.${kind}`)
    edits.set(id, { ...own, locked: [...lock] })
    return edit(id)
  }

  /** Свои полки медиатек на главной */
  const LIBS = { l1: ['Фильмы', 'kind=movie'], l2: ['Сериалы', 'kind=series'], l3: ['Аниме', 'anime=true'] } as Record<string, [string, string]>
  const libraryShelves = (rows: string[]) => rows.filter(id => LIBS[id]).map(id => ({ id: `library:${id}`, kind: 'titles' as const, title: `Новое: ${LIBS[id]![0].toLowerCase()}`, query: `library=${id}`, items: ids.map(card).filter(x => (x.kind === 'movie' ? 'l1' : x.anime ? 'l3' : 'l2') === id).slice(0, 12) }))

  // ─── Пульт ───
  const others: PlayerDevice[] = [
    { id: 'd1', name: 'Этот браузер', platform: 'web', current: true, playing: null },
    { id: 'd2', name: 'Гостиная', platform: 'tvos', current: false, playing: null },
    { id: 'd3', name: 'iPad на кухне', platform: 'ios', current: false, playing: { titleId: 'height', title: 'Высота', positionMs: 31 * MIN, durationMs: 104 * MIN, paused: false } },
  ]
  let hear: ((m: LiveHear) => void) | null = null
  function command(id: string, b: DeviceCommand) {
    const d = others.find(x => x.id === id) ?? missing()
    if (d.current) { hear?.({ type: 'command', command: b, from: 'Телефон' }); return }
    if (b.type === 'play' && b.titleId) d.playing = { titleId: b.titleId, title: card(b.titleId).title, positionMs: b.positionMs ?? 0, durationMs: card(b.titleId).runtimeMs ?? 24 * MIN, paused: false }
    else if (b.type === 'stop') d.playing = null
    else if (d.playing) Object.assign(d.playing, b.type === 'seek' ? { positionMs: b.positionMs } : b.type === 'pause' ? { paused: true } : b.type === 'play' ? { paused: false } : {})
  }
  /** Проверка руками: в консоли __live({ type: 'command', command: { type: 'pause' }, from: 'Телефон' }) */
  function socket(): Socket {
    const s: Socket = { readyState: 0, onopen: null, onclose: null, onmessage: null, send: () => {}, close: () => { Object.assign(s, { readyState: 3 }); hear = null } }
    setTimeout(() => {
      Object.assign(s, { readyState: 1 })
      hear = m => s.onmessage?.call(s as WebSocket, new MessageEvent('message', { data: JSON.stringify(m) }))
      ;(window as unknown as { __live: typeof hear }).__live = hear
      s.onopen?.call(s as WebSocket, new Event('open'))
    }, 50)
    return s
  }

  // ─── Дополняем ответы старых моков ───
  const deep = (v: Version): Version => ({ ...v, canSave: true, video: { fps: 23.976, bitDepth: v.codec === 'hevc' ? 10 : 8, profile: v.codec === 'hevc' ? 'Main 10' : 'High', pixelFormat: v.codec === 'hevc' ? 'yuv420p10le' : 'yuv420p', colorSpace: 'bt709' } })
  function more(d: TitleDetail): TitleDetail {
    if (old) return d
    const e = extra(d)
    const has = d.available
    return {
      ...d, logo: logoOf(d.id), tags: e.tags, studios: e.studios, countries: e.countries,
      trailers: d.id === 'canyon' ? [] : [...(has && d.id === 'saito' ? [{ name: 'Трейлер второго сезона', source: 'local' as const, id: 'x1', lang: 'ru' }] : []), { name: 'Официальный трейлер', source: 'youtube', id: 'aaaaaaaaaaa', lang: 'en' }],
      extras: d.id === 'saito' ? [{ id: 'x1', kind: 'trailer', title: 'Трейлер второго сезона', durationMs: 92_000, still: c.img(1036, 640, 360) }, { id: 'x2', kind: 'behind', title: 'Как рисовали туннели', durationMs: 11 * MIN, still: c.img(1044, 640, 360) }, { id: 'x3', kind: 'deleted', title: 'Сцена на мосту', durationMs: 3 * MIN, still: c.img(1047, 640, 360) }, { id: 'x4', kind: 'interview', title: 'Разговор с режиссёром', durationMs: 24 * MIN, still: null }] : [],
      ratings: d.rating ? [{ source: 'tmdb', name: 'TMDB', value: d.rating, max: 10, votes: 18_422, url: 'https://www.themoviedb.org/' }, { source: 'imdb', name: 'IMDb', value: Math.max(1, d.rating - 0.3), max: 10, votes: 96_100, url: 'https://www.imdb.com/' }, ...(d.anime ? [{ source: 'anilist', name: 'AniList', value: 84, max: 100, votes: null, url: 'https://anilist.co/' }, { source: 'plugin:club', name: 'Киноклуб', icon: SIGNS.tape, value: 9, max: 10, votes: 41, url: null }] : [{ source: 'plugin:shelf', name: 'Киноклуб', icon: SIGNS.tape, value: Math.round(e.critic * 10), max: 100, votes: null, url: null }])] : [],
      sources: c.me.roles.includes('admin') ? { title: 'TMDB', overview: 'TMDB', images: 'AniList' } : null,
      versions: d.versions.map(deep),
    }
  }
  const NAMES = ['Пролог', 'Последний поезд', 'Туннель', 'Объявление', 'Станция без имени', 'Утро']
  function session(s: PlaybackSession, extraId?: string | null): PlaybackSession {
    if (old) return s
    const chapters: Chapter[] = NAMES.map((title, i) => ({ startMs: Math.round(i * s.durationMs / NAMES.length), title, image: c.img([1022, 1036, 1044, 227, 232, 1078][i]!, 320, 180) }))
    const x = extraId ? more(c.detail(s.title.id)).extras!.find(e => e.id === extraId) ?? missing() : null
    return { ...s, version: deep(s.version), chapters: x ? [] : chapters, ...(x && { extra: { id: x.id, title: x.title, kind: x.kind }, episode: null, next: null, prev: null, markers: [], positionMs: 0 }) }
  }

  const routes: Route[] = old ? [] : [
    ['GET', /^\/titles$/, (_, q): Page<TitleCard> => { const all = c.flags.get('empty') ? [] : sorted(q); return { items: all, nextCursor: null, total: all.length } }],
    ['GET', /^\/titles\/facets$/, (_, q) => facets(q)],
    ['GET', /^\/titles\/ids$/, (_, q) => sorted(q).map(x => x.id)],
    ['POST', /^\/titles\/bulk$/, (_, __, b) => bulk(b)],
    ['POST', /^\/admin\/titles\/bulk$/, (_, __, b) => bulk(b)],
    ['GET', /^\/favorites$/, favorites],
    ['PUT', /^\/episodes\/(.+)\/favorite$/, (m, _, b: Body) => { lovedEpisodes[b.value ? 'add' : 'delete'](m[1]!) }],
    ['PUT', /^\/people\/(.+)\/favorite$/, (m, _, b: Body) => { lovedPeople[b.value ? 'add' : 'delete'](decodeURIComponent(m[1]!)) }],
    ['GET', /^\/playlists$/, () => lists.map(view)],
    ['GET', /^\/playlists\/people$/, () => [{ id: 'u3', name: 'Ника' }, { id: 'u2', name: 'Лев' }]],
    ['POST', /^\/playlists$/, (_, __, b: Body) => { const p: List = { id: `pl${Date.now()}`, title: String(b.title), description: (b.description as string) || null, mine: true, canEdit: true, shared: !!b.shared, editors: [], items: ((b.items as PlaylistAdd[]) ?? []).flatMap(unfold) }; lists = [p, ...lists]; return view(p) }],
    ['GET', /^\/playlists\/([^/]+)$/, (m) => { const p = pl(m[1]!); return { ...view(p), items: p.items } }],
    ['PATCH', /^\/playlists\/([^/]+)$/, (m, _, b: Body) => { const p = pl(m[1]!); const { editorIds, ...rest } = b; Object.assign(p, rest); if (editorIds) p.editors = [{ id: 'u3', name: 'Ника' }, { id: 'u2', name: 'Лев' }].filter(x => (editorIds as string[]).includes(x.id)); return view(p) }],
    ['DELETE', /^\/playlists\/([^/]+)$/, (m) => { lists = lists.filter(x => x.id !== m[1]) }],
    ['POST', /^\/playlists\/([^/]+)\/items$/, (m, _, b: PlaylistAdd[]) => { pl(m[1]!).items.push(...b.flatMap(unfold)) }],
    ['PUT', /^\/playlists\/([^/]+)\/order$/, (m, _, b: string[]) => { const p = pl(m[1]!); p.items = b.map(k => p.items.find(i => i.key === k)!).filter(Boolean) }],
    ['DELETE', /^\/playlists\/([^/]+)\/items\/(.+)$/, (m) => { const p = pl(m[1]!); p.items = p.items.filter(i => i.key !== m[2]) }],
    ['POST', /^\/queue$/, (_, __, b: { from: QueueFrom }) => queue(b.from)],
    ['GET', /^\/admin\/titles\/([^/]+)\/edit$/, m => edit(m[1]!)],
    ['PATCH', /^\/admin\/titles\/([^/]+)$/, (m, _, b) => save(m[1]!, b)],
    ['PATCH', /^\/admin\/episodes\/(.+)$/, (m, _, b: Body) => { const t = m[1]!.replace(/-\d+-\d+$/, ''); Object.assign(c.allEpisodes(t).find(e => e.id === m[1]) ?? missing(), b) }],
    ['GET', /^\/admin\/titles\/([^/]+)\/images$/, async (m, q) => { await new Promise(r => setTimeout(r, 600)); return offers(m[1]!, q.get('kind') as ImageKind) }],
    ['PUT', /^\/admin\/titles\/([^/]+)\/images\/(.+)$/, (m, _, b: unknown) => image(m[1]!, m[2] as ImageKind, b instanceof Blob ? URL.createObjectURL(b) : (b as { url: string }).url)],
    ['DELETE', /^\/admin\/titles\/([^/]+)\/images\/(.+)$/, m => image(m[1]!, m[2] as ImageKind, null)],
    ['DELETE', /^\/admin\/files\/(.+)$/, () => {}],
    ['GET', /^\/devices\/players$/, () => others],
    ['POST', /^\/devices\/([^/]+)\/command$/, (m, _, b) => command(m[1]!, b)],
  ]
  return { routes, select, more, session, socket, libraryShelves, lovedEpisodes, lovedPeople }
}
