import type { DiscoverItem, OwnRow, OwnShelf, TitleCard } from '../types'
import { ApiFailure } from '../client'

type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: Record<string, never> & { [k: string]: unknown }) => unknown]
/** Свои полки в памяти страницы: заведены две, остальные — чем занимались */
export function ownShelves(c: { titles: (q: URLSearchParams) => TitleCard[], explore: (q: URLSearchParams) => { items: DiscoverItem[], pages: number }, old: boolean }): Route[] {
  if (c.old) return []
  let list: OwnShelf[] = [
    { id: 'o1', title: 'Короткое на вечер', section: 'movies', source: 'all', query: 'minutesTo=120&minRating=7', home: true },
    { id: 'o2', title: 'Драмы с озвучкой', section: 'series', source: 'server', query: 'genres=%D0%94%D1%80%D0%B0%D0%BC%D0%B0&dubbed=true', home: false },
  ]
  let seq = 2
  const find = (id: string) => { const s = list.find(x => x.id === id); if (!s) throw new ApiFailure(404, 'not_found', 'Не найдено'); return s }
  const row = (s: OwnShelf): OwnRow => {
    const q = new URLSearchParams(s.query)
    if (s.source === 'all') { q.set('section', s.section); const p = c.explore(q); return { shelf: s, items: p.items, more: p.pages > 1 } }
    q.set('anime', String(s.section === 'anime'))
    if (s.section !== 'anime') q.set('kind', s.section === 'movies' ? 'movie' : 'series')
    return { shelf: s, items: c.titles(q), more: false }
  }
  return [
    ['GET', /^\/shelves$/, () => list],
    ['GET', /^\/shelves\/rows$/, (_, q) => list.filter(s => (q.get('on') === 'home' ? s.home : s.section === q.get('on'))).map(row)],
    ['PUT', /^\/shelves\/order$/, (_, __, b) => { const ids = b.ids as unknown as string[]; list = [...list].sort((x, y) => ids.indexOf(x.id) - ids.indexOf(y.id)) }],
    ['POST', /^\/shelves$/, (_, __, b) => {
      if (list.length >= 20) throw new ApiFailure(400, 'invalid', 'своих полок может быть не больше 20: удалите лишнюю')
      const s = { home: false, ...b, id: `o${++seq}` } as unknown as OwnShelf
      list = [...list, s]
      return s
    }],
    ['PATCH', /^\/shelves\/([^/]+)$/, (m, _, b) => { const s = { ...find(m[1]!), ...b } as OwnShelf; list = list.map(x => (x.id === s.id ? s : x)); return s }],
    ['DELETE', /^\/shelves\/([^/]+)$/, (m) => { find(m[1]!); list = list.filter(x => x.id !== m[1]) }],
  ]
}
