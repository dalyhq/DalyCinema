import { describe, expect, test } from 'bun:test'
import type { Facets } from '../app/api/types'
import { followed } from '../app/composables/useLanguage'
import { knownFilters, readFilters } from '../app/utils/catalog'

const ALL = ['ru', 'en', 'uk']

describe('язык сайта', () => {
  test('идёт за сервером, если человек этот язык знает', () => {
    expect(followed('en', 'ru', ['en-US', 'de-DE', 'ru-RU'], ALL)).toBe('ru')
    expect(followed('en', 'ru', ['en-US', 'de-DE'], ALL)).toBe('en')
    expect(followed('en', 'de', ['de-DE'], ALL)).toBe('en')
  })
  test('выбранный раньше язык остаётся', () => {
    expect(followed('uk', 'ru', ['en-US', 'ru-RU'], ALL)).toBe('uk')
  })
})

test('жанр из ссылки на языке сайта узнаётся в списке сервера', () => {
  const facets = { genres: [{ value: 'Драма', name: 'Drama', count: 2 }], countries: [{ value: 'Япония', name: 'Japan', count: 1 }] } as Facets
  const f = knownFilters(readFilters({ genres: 'Drama,Драма,Western', countries: 'Japan' }), facets)
  expect([f.genres, f.countries]).toEqual([['Драма', 'Western'], ['Япония']])
  expect(knownFilters(readFilters({ genres: 'Drama' }), null).genres).toEqual(['Drama'])
})
