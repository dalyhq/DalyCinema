import { describe, expect, test } from 'bun:test'
import { exploreCount, exploreQuery, ownPath, readExplore, sameQuery, writeExplore } from '../app/utils/exploreFilter'
import { mixShelves } from '../app/utils/shelves'
import type { OwnShelf } from '../app/api/types'

const shelf = (s: Partial<OwnShelf>): OwnShelf => ({ id: 'x', title: 'Вечер', section: 'movies', source: 'all', query: '', home: false, ...s })
describe('отбор во «всём кино»', () => {
  test('адрес → состояние → запрос', () => {
    const q = { genres: '18,35', withoutGenres: '27', yearFrom: '1990', minutesTo: '90', unseen: 'true', page: '3', on: 'x' }
    const f = readExplore(q)
    expect(f.genres).toEqual(['18', '35'])
    expect(exploreQuery(f)).toEqual({ genres: '18,35', withoutGenres: '27', yearFrom: '1990', minutesTo: '90', unseen: 'true' })
    expect(exploreCount(f)).toBe(6)
  })
  test('ссылки прежних версий понятны и переписываются на новый лад', () => {
    const f = readExplore({ genre: '18', year: '2019' })
    expect(exploreQuery(f)).toEqual({ genres: '18', yearFrom: '2019', yearTo: '2019' })
    expect(Object.keys(writeExplore(f))).toContain('genre')
    expect(writeExplore(f).genre).toBeUndefined()
  })
  test('пустое — не отбор', () => { expect(exploreCount(readExplore({ genres: '', unseen: 'false' }))).toBe(0) })
})
describe('своя полка', () => {
  test('порядок параметров не важен', () => {
    expect(sameQuery('a=1&b=%D0%B0%20%D0%B1', 'b=%D0%B0+%D0%B1&a=1&c=')).toBe(true)
    expect(sameQuery('a=1', 'a=2')).toBe(false)
  })
  test('открывается страницей раздела с тем же отбором', () => {
    expect(ownPath(shelf({ query: 'genres=18,35&minRating=7' }))).toEqual({ path: '/movies', query: { genres: '18,35', minRating: '7', shelf: 'x' } })
    expect(ownPath(shelf({ section: 'anime', source: 'server', query: 'unplayed=true&dubbed=true' }))).toEqual({ path: '/anime', query: { on: 'server', seen: 'unplayed', dubbed: 'true', shelf: 'x' } })
  })
  test('стоит после главных полок и держит свой порядок', () => {
    const wide = (id: string) => ({ id, title: id, reason: null, more: false, items: [{}] }) as never
    const own = ['a', 'b'].map(id => ({ shelf: shelf({ id }), items: [], more: false }))
    expect(mixShelves({ shelves: [wide('trending'), wide('for-you'), wide('new')], brands: [] }, null, own).map(r => r.id)).toEqual(['trending', 'for-you', 'own:a', 'own:b', 'new'])
  })
})
