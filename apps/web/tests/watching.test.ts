import { describe, expect, test } from 'bun:test'
import { watching } from '../app/api/mock/watching'
import type { TitleCard } from '../app/api/types'
import { showState } from '../app/utils/watching'

describe('мои сериалы', () => {
  test('включить, нет на сервере, ждём', () => {
    expect(showState({ left: 2, target: { titleId: 't' } as never })).toBe('play')
    expect(showState({ left: 2, target: null })).toBe('absent')
    expect(showState({ left: 0, target: null })).toBe('wait')
  })
  test('встроенные данные держат порядок сервера и раздел', () => {
    const cards = Array.from({ length: 12 }, (_, i) => ({ id: `t${i}`, kind: 'series', anime: i > 7 }) as TitleCard)
    const episodes = (id: string) => Array.from({ length: 8 }, (_, i) => ({ id: `${id}-${i}`, season: 1, number: i + 1, durationMs: 1000 }) as never)
    const list = watching('series', cards, episodes)
    expect(list.map(showState)).toEqual(['play', 'play', 'play', 'absent', 'wait', 'wait'])
    expect(list.every(s => s.ready <= s.left && !s.title.anime)).toBe(true)
    expect(watching('anime', cards, episodes).every(s => s.title.anime)).toBe(true)
  })
})
