// Моки раздела «Фильмы»: что ещё в кино, саги, длина. `?saga=done` — вся сага просмотрена, `new` — ни одна часть ещё не начата
import type { DiscoverItem, Premiere, Saga, SagaDetail, SagaPart, TitleDetail } from '../types'
import { ApiFailure } from '../client'

type Route = [string, RegExp, (m: string[], q: URLSearchParams) => unknown]
const day = (n: number) => new Date(Date.now() + n * 86_400_000).toISOString().slice(0, 10)
const CHOICES = [{ id: 'movies-short', title: 'До полутора часов' }, { id: 'movies-long', title: 'На весь вечер' }]
const NAMES: [name: string, parts: string[]][] = [
  ['Северный ветер', ['Северный ветер', 'Северный ветер: Обратный путь', 'Северный ветер: Последний маяк на краю замёрзшего моря', 'Северный ветер: Оттепель', 'Северный ветер: Возвращение']],
  ['Смотритель', ['Смотритель', 'Смотритель и море', 'Смотритель возвращается домой']],
  ['Полуночный трамвай', ['Полуночный трамвай', 'Полуночный трамвай 2']],
]

export function films(flags: URLSearchParams) {
  const waits = new Map<string, boolean>()
  /** Каждый третий фильм, которого нет на сервере, ещё не вышел */
  const premiere = (n: number, key: string): Premiere | null => (n % 3 ? null : { showing: n % 2 === 0, cinema: day(n % 2 ? 40 : -20), home: n % 4 ? null : day(22), waiting: waits.get(key) ?? false })
  const mark = (d: DiscoverItem): DiscoverItem => (d.kind === 'movie' && !d.anime && !d.available ? { ...d, premiere: premiere(d.id % 1000, d.titleId ?? '') } : d)

  function saga(n: number, all: DiscoverItem[]): SagaDetail {
    const [name, titles] = NAMES[n]!
    const pool = all.filter(d => d.backdropUrl && d.posterUrl)
    const seen = flags.get('saga') === 'done' ? 9 : flags.get('saga') === 'new' ? 0 : n === 0 ? 2 : n === 1 ? 1 : 0
    const parts: SagaPart[] = titles.map((title, i) => {
      const later = n === 0 && i === 4
      const base = pool[(n * 3 + i) % pool.length]!
      const here = i < 3
      return {
        item: { ...base, title, originalTitle: null, year: 2015 + i * 3 - n, reason: null, available: here, titleId: here ? base.titleId ?? 'northern-light' : null, premiere: later ? { showing: false, cinema: day(200), home: null, waiting: false } : null },
        date: later ? day(200) : `${2015 + i * 3 - n}-03-14`, out: !later, watched: !later && i < seen, progress: n === 0 && i === 2 && seen === 2 ? 0.35 : 0,
      }
    })
    const next = parts.find(p => p.out && !p.watched) ?? null
    const out = parts.filter(p => p.out)
    return { id: `s${n}`, name, posterUrl: (next ?? parts[0]!).item.posterUrl, backdropUrl: (next ?? parts[0]!).item.backdropUrl, total: out.length, watched: out.filter(p => p.watched).length, next, parts }
  }
  const sagas = (all: DiscoverItem[]): Saga[] => NAMES.map((_, n) => saga(n, all)).filter(s => s.next)

  return {
    mark, sagas,
    shelves: [['movies-out', 'Уже в хорошем качестве', null, 'movies'], ['movies-cinema', 'Пока только в кино', null, 'movies'], ['movies-short', 'До полутора часов', null, 'movies']] as [string, string, null, string][],
    choices: (id: string) => (id === 'movies-short' ? CHOICES : null),
    /** «Пока только в кино» — такие, каких на сервере нет */
    shown: (id: string, items: DiscoverItem[]) => (id === 'movies-cinema' ? items.slice(0, 7).map((d, i) => ({ ...d, id: d.id + 1000 * (i + 2), titleId: null, available: false, premiere: { ...premiere(6, '')!, home: i % 2 ? null : day(12 + i * 9) } })) : items),
    /** На странице — всё сразу: и не вышел, и часть саги */
    more: (t: TitleDetail, n: number): TitleDetail => (t.kind !== 'movie' ? t : { ...t, premiere: t.available ? null : premiere(n * 3, t.id), saga: t.available ? { id: 's0', name: NAMES[0]![0] } : null }),
    routes: (all: () => DiscoverItem[]): Route[] => [
      ['PUT', /^\/titles\/([^/]+)\/wait$/, (m) => { waits.set(m[1]!, true) }],
      ['DELETE', /^\/titles\/([^/]+)\/wait$/, (m) => { waits.set(m[1]!, false) }],
      ['GET', /^\/sagas\/s(\d)$/, (m) => { const n = Number(m[1]); if (!NAMES[n]) throw new ApiFailure(404, 'not_found', 'Не найдено'); return saga(n, all()) }],
      ['GET', /^\/explore\/movies-long$/, () => ({ title: 'На весь вечер', page: 1, pages: 1, items: all().filter(d => d.kind === 'movie').map(mark).reverse() })],
    ],
  }
}
