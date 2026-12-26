import { expect, test } from 'bun:test'
import { isDrawn } from '../app/utils/drawn'

test('4K делаем только рисованному, на каком бы языке ни был жанр', () => {
  expect(isDrawn({ anime: true, genres: [] })).toBe(true)
  for (const g of ['Мультфильм', 'Animation', 'Мультфільм', 'Анимация']) expect(isDrawn({ anime: false, genres: ['Комедия', g] })).toBe(true)
  expect(isDrawn({ anime: false, genres: ['Драма', 'Комедия'] })).toBe(false)
})
