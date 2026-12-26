// Моки раздела «Аниме». `?ani=silent` — AniList не ответил, `new` — о тайтле ещё не спрашивали, `end` — показ окончен
import type { Airing, AnimeInfo, DiscoverItem, MyPage, SeasonPage, TitleCard, TitleDetail, WatchStatus } from '../types'
import { ApiFailure } from '../client'
import { thumbOf } from '../../utils/score'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]
interface Ctx { flags: URLSearchParams, cards: Map<string, TitleCard>, absent: Set<string>, all: () => DiscoverItem[] }
const pause = (ms: number) => new Promise(ok => setTimeout(ok, ms))
const STATUSES = ['watching', 'planned', 'completed', 'paused', 'dropped'] as const
const LONG = ['Я переродился смотрителем маяка в мире, где море давно высохло, и теперь ко мне приходят корабли-призраки', 'Тихая служба ночных троллейбусов, 2 сезон', 'Повар последнего дирижабля', 'Кто-то переставляет вехи на Соляной дороге', 'Кодама и сорок фонарей', 'Архив ненаписанных писем', 'Мой сосед — отставной бог грозы, который боится грома']

export function anime({ flags, cards, absent, all }: Ctx) {
  const old = flags.has('old')
  const own = new Map<string, { status: WatchStatus | null, score: number | null }>([['saito', { status: null, score: 9 }], ['height', { status: 'paused', score: null }], ['canyon', { status: 'dropped', score: 3 }]])
  const statusOf = (c: TitleCard): WatchStatus | null => own.get(c.id)?.status ?? (c.watched ? 'completed' : c.id === 'saito' || c.id === 'fog-river' ? 'watching' : c.inList ? 'planned' : null)
  const marks = (c: TitleCard) => ({ myStatus: statusOf(c), myScore: own.get(c.id)?.score ?? null, liked: thumbOf(own.get(c.id)?.score ?? null) || c.liked })
  const card = (id: string) => cards.get(id) ?? (() => { throw new ApiFailure(404, 'not_found', 'Не найдено') })()

  const next = () => { const d = new Date(); d.setDate(d.getDate() + 2); d.setHours(17, 30, 0, 0); return d.toISOString() }
  const cast = [['Мио Сайто', true, 'Харуто Иноуэ'], ['Начальник станции', true, 'Константин Варфоломеевич Преображенский-Залесский'], ['Девочка с красным зонтом, которую никто не помнит', false, 'Юки Морита'], ['Кот Билетик', false, null], ['Голос из громкоговорителя', false, 'Рэн Аоки']] as const
  const info = (id: string): AnimeInfo => ({
    format: card(id).kind === 'movie' ? 'MOVIE' : 'TV', source: 'LIGHT_NOVEL', status: flags.get('ani') === 'end' ? 'FINISHED' : 'RELEASING', announced: false, studios: ['Kawa Animation'], episodes: 24,
    next: flags.get('ani') === 'end' || card(id).kind === 'movie' ? null : { airsAt: next(), season: 2, episode: 14 },
    characters: cast.map(([name, main, voice], i) => ({ name, main, imageUrl: i === 3 ? null : cards.get('saito')!.poster!, actor: voice ? { personId: i === 0 ? 'p1' : null, name: voice, photoUrl: null } : null })),
    fillers: card(id).kind === 'series' ? 2 : 0, malId: 1, anilistId: 1,
  })
  const more = (d: TitleDetail): TitleDetail => (old ? d : { ...d, ...marks(d), animeInfo: d.anime && !['new', 'silent'].includes(flags.get('ani') ?? '') ? info(d.id) : null })

  function schedule(from: string, to: string): Airing[] {
    const pool = all().filter(d => d.anime)
    const start = new Date(from)
    const out: Airing[] = []
    for (let day = 0; day < 8; day++) {
      for (let i = 0; i < 9; i++) {
        const at = new Date(start.getFullYear(), start.getMonth(), start.getDate() + day, 9 + i * 1.6, (i * 25) % 60)
        if (at < start || at >= new Date(to) || (day === 4 && i > 1)) continue
        const base = pool[(day * 3 + i) % pool.length]!
        const known = i % 4 === 0
        const item = known ? base : { ...base, id: 500 + day * 10 + i, titleId: null, available: false, title: LONG[(day + i) % LONG.length]! }
        out.push({ airsAt: at.toISOString(), episode: 1 + ((day * 7 + i * 3) % 24), format: i % 5 === 3 ? 'ONA' : 'TV', item, mine: known && !!item.titleId, here: known && !!item.titleId && at < new Date() })
      }
    }
    return out
  }

  function mine(q: URLSearchParams): MyPage {
    if (old) throw new ApiFailure(404, 'not_found', 'Не найдено')
    const list = [...cards.values()].filter(c => q.get('anime') !== 'true' || c.anime)
    const status = (q.get('status') ?? 'watching') as WatchStatus
    const found = list.filter(c => statusOf(c) === status)
    if (q.get('sort') === 'title') found.sort((a, b) => a.title.localeCompare(b.title))
    return {
      title: '', page: 1, pages: 1, total: found.length, counts: Object.fromEntries(STATUSES.map(s => [s, list.filter(c => statusOf(c) === s).length])) as MyPage['counts'],
      items: found.map(c => ({ provider: 'library', id: 0, kind: c.kind, anime: c.anime, title: c.title, originalTitle: c.originalTitle ?? null, year: c.year ?? null, overview: c.overview ?? null, posterUrl: c.poster ?? null, backdropUrl: c.backdrop ?? null, rating: c.rating ?? null, genres: c.genres, titleId: c.id, available: !absent.has(c.id), reason: null, inList: c.inList, myScore: own.get(c.id)?.score ?? null })),
    }
  }

  const routes: Route[] = [
    ['GET', /^\/anime\/schedule$/, async (_, q) => { await pause(350); return flags.get('ani') === 'silent' ? { ready: false, items: [] } : { ready: true, items: schedule(q.get('from')!, q.get('to')!) } }],
    ['GET', /^\/anime\/season$/, async (_, q): Promise<SeasonPage> => {
      await pause(300)
      const page = Number(q.get('page') ?? 1)
      const list = all().filter(d => d.anime && (!q.get('format') || (q.get('format') === 'movie') === (d.kind === 'movie')))
      const items = page > 2 ? [] : Array.from({ length: list.length ? 24 : 0 }, (_, i) => ({ ...list[i % list.length]!, id: page * 100 + i, titleId: i < 2 && page === 1 ? list[i]!.titleId : null, available: i < 2 && page === 1, title: i % 5 === 1 ? LONG[i % LONG.length]! : list[i % list.length]!.title }))
      return { title: '', season: (q.get('season') ?? 'fall') as SeasonPage['season'], year: Number(q.get('year')), items, page, pages: 2 }
    }],
    ['GET', /^\/anime\/random$/, () => { const l = all().filter(d => d.anime); return l[Math.floor(Math.random() * l.length)] }],
    ['GET', /^\/titles\/([^/]+)\/anime$/, async (m) => { await pause(1800); return flags.get('ani') === 'silent' || !card(m[1]!).anime ? null : info(m[1]!) }],
    ['PUT', /^\/titles\/([^/]+)\/status$/, (m, _, b) => { const c = card(m[1]!); own.set(c.id, { score: own.get(c.id)?.score ?? null, status: b.status === 'planned' ? null : b.status }); if (b.status === 'planned') c.inList = true; if (b.status === 'dropped' || !b.status) c.inList = false; return { ...marks(c), inList: c.inList } }],
    ['PUT', /^\/titles\/([^/]+)\/score$/, (m, _, b) => { const c = card(m[1]!); own.set(c.id, { status: own.get(c.id)?.status ?? null, score: b.score }); c.liked = 0; return { ...marks(c), inList: c.inList } }],
    ['GET', /^\/my$/, async (_, q) => { await pause(200); return mine(q) }],
  ]
  return { routes, more, marks }
}
