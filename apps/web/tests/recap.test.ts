import { describe, expect, test } from 'bun:test'
import type { ExploreShelf, TitleCard } from '../app/api/types'
import { wrapText } from '../app/utils/recap'
import { mixShelves } from '../app/utils/shelves'

const fits = (n: number) => (s: string) => s.length <= n

describe('итоги года: слова на картинке', () => {
  test('переносятся по словам', () => {
    expect(wrapText('Корабль во льдах', fits(10), 3)).toEqual(['Корабль во', 'льдах'])
  })
  test('число не отрывается от своего слова', () => {
    expect(wrapText('всего 147\u00a0серий', fits(10), 3)).toEqual(['всего', '147\u00a0серий'])
  })
  test('лишнее — под многоточие, и оно тоже влезает', () => {
    const lines = wrapText('Смена на маяке в самую долгую ночь', fits(10), 2)
    expect(lines).toHaveLength(2)
    expect(lines[1]!.endsWith('…')).toBe(true)
    expect(lines.every(l => l.length <= 10)).toBe(true)
  })
})

describe('полка сезона на главной', () => {
  const shelf = (id: string) => ({ id, title: id, items: [{ id: 1 }] }) as unknown as ExploreShelf
  const mix = (...ids: string[]) => mixShelves({ shelves: ids.map(shelf), brands: [], sagas: [] }, { shelves: [{ kind: 'titles', id: 'recent', title: 'Новое', items: [{ id: 't' } as unknown as TitleCard] }] } as never).map(r => r.id)

  test('стоит сразу за «Для вас», раньше библиотечных', () => {
    expect(mix('trending', 'for-you', 'season', 'gems')).toEqual(['trending', 'for-you', 'season', 'recent', 'gems'])
  })
  test('советов ещё нет — место то же', () => {
    expect(mix('trending', 'season', 'gems')).toEqual(['trending', 'season', 'recent', 'gems'])
  })
})
