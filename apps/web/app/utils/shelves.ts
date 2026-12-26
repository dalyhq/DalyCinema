import type { Brand, Explore, ExploreShelf, Home, HomeSettings, OwnRow, Saga, Shelf, TitleCard } from '~/api/types'

export type HomeRow = Shelf | ({ kind: 'explore' } & ExploreShelf) | { kind: 'brands', id: string, items: Brand[] } | { kind: 'sagas', id: string, items: Saga[] } | ({ kind: 'own', id: string, title: string, reason?: null } & OwnRow)

/** Главная: «Продолжить», что смотрят, студии, «Для вас», свои полки, а дальше полки витрины вперемежку с библиотечными */
export function mixShelves(explore: Pick<Explore, 'shelves' | 'brands' | 'sagas'> | null, home: Pick<Home, 'shelves'> | null, own: OwnRow[] = []): HomeRow[] {
  const wide: HomeRow[] = (explore?.shelves ?? []).filter(s => s.items.length).map(s => ({ kind: 'explore', ...s }))
  const mine = (home?.shelves ?? []).filter(s => s.items.length)
  // «Для вас» и «Похоже на…» есть и там и там: про всё кино интереснее
  const rest = mine.filter(s => s.kind === 'titles' && !explore?.shelves.some(e => e.id === s.id || e.title === s.title))
  if (wide.length) rest.sort((a, b) => Number(b.id === 'list') - Number(a.id === 'list'))
  const rows: HomeRow[] = [...mine.filter(s => s.kind === 'continue'), ...wide.splice(0, 1)]
  if (explore?.brands.length) rows.push({ kind: 'brands', id: 'brands', items: explore.brands })
  if (explore?.sagas?.length) rows.push({ kind: 'sagas', id: 'sagas', items: explore.sagas })
  if (wide[0]?.id === 'for-you') rows.push(wide.shift()!)
  // Сезон короткий: пока он идёт, полка на виду
  if (wide[0]?.id === 'season') rows.push(wide.shift()!)
  rows.push(...own.map(o => ({ kind: 'own' as const, id: `own:${o.shelf.id}`, title: o.shelf.title, ...o })))
  while (rest.length || wide.length) rows.push(...rest.splice(0, 1), ...wide.splice(0, 1))
  return rows
}

type Sections = HomeSettings['sections']
/** Порядок человека; полок, которых он не расставлял, — в конце, как их прислал сервер */
export function orderRows<T extends { id: string }>(rows: T[], sections: Sections): T[] {
  const at = new Map(sections.map((s, i) => [s.id, i]))
  return rows.map((r, i) => ({ r, k: at.get(r.id) ?? sections.length + i })).sort((a, b) => a.k - b.k).map(x => x.r)
}
/** Главная по настройкам: свой порядок, без спрятанного и, если просили, без просмотренного */
export function arrangeRows(rows: HomeRow[], home: HomeSettings, watched: (c: TitleCard) => boolean = c => c.watched): HomeRow[] {
  const hidden = new Set(home.sections.filter(s => s.hidden).map(s => s.id))
  const shown = orderRows(rows, home.sections).filter(r => !hidden.has(r.id))
  if (!home.hideWatched) return shown
  return shown.map(r => (r.kind === 'titles' && r.id !== 'list' ? { ...r, items: r.items.filter(c => !watched(c)) } : r)).filter(r => r.items.length)
}
/** Значок у полок плагинов; undefined — полка своя, значка не нужно */
export const shelfIcon = (r: HomeRow) => (r.id.startsWith('plugin:') ? (r.kind === 'explore' ? r.icon : null) ?? null : undefined)
