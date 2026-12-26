import { describe, expect, test } from 'bun:test'
import type { Airing } from '../app/api/types'
import { airingDays, seasonDiff, seasonOf, seasonShift, timeTo } from '../app/utils/anime'
import { weekStart } from '../app/utils/follow'

describe('сезоны аниме', () => {
  test('зима — первые три месяца, соседи переходят через год', () => {
    expect(seasonOf(new Date(2026, 11, 22))).toEqual({ season: 'fall', year: 2026 })
    expect(seasonOf(new Date(2026, 2, 31))).toEqual({ season: 'winter', year: 2026 })
    expect(seasonShift({ season: 'fall', year: 2026 }, 1)).toEqual({ season: 'winter', year: 2027 })
    expect(seasonShift({ season: 'winter', year: 2026 }, -5)).toEqual({ season: 'fall', year: 2024 })
    expect(seasonDiff({ season: 'winter', year: 2027 }, { season: 'fall', year: 2026 })).toBe(1)
  })
})

describe('расписание', () => {
  const at = (d: Date) => ({ airsAt: d.toISOString() }) as Airing
  test('день — по часам зрителя, а не по UTC', () => {
    const start = weekStart(new Date(2026, 11, 23))
    const days = airingDays([at(new Date(2026, 11, 21, 0, 5)), at(new Date(2026, 11, 27, 23, 55)), at(new Date(2026, 11, 28, 0, 1))], start)
    expect(days.map(d => d.items.length)).toEqual([1, 0, 0, 0, 0, 0, 1])
  })
  test('до суток — часами, дальше — днями календаря', () => {
    const now = new Date(2026, 11, 22, 20, 0)
    expect(timeTo(new Date(2026, 11, 22, 20, 0, 20), now)).toEqual({ n: 1, unit: 'minute' })
    expect(timeTo(new Date(2026, 11, 22, 19, 30), now)).toEqual({ n: -30, unit: 'minute' })
    expect(timeTo(new Date(2026, 11, 23, 9, 0), now)).toEqual({ n: 13, unit: 'hour' })
    // Через 45 часов, но это послезавтра
    expect(timeTo(new Date(2026, 11, 24, 17, 0), now)).toEqual({ n: 2, unit: 'day' })
    expect(timeTo(new Date(2026, 11, 20, 23, 0), now)).toEqual({ n: -2, unit: 'day' })
  })
})
