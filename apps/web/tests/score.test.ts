import { describe, expect, test } from 'bun:test'
import { digitScore, friendsScore, thumbOf } from '../app/utils/score'

describe('оценка', () => {
  test('до четырёх — не нравится, от восьми — нравится', () => {
    expect([null, 1, 4, 5, 7, 8, 10].map(thumbOf)).toEqual([0, -1, -1, 0, 0, 1, 1])
  })
  test('средняя — только по тем, кто оценил', () => {
    expect(friendsScore([{ name: 'Ника', score: 9 }, { name: 'Лев', score: 7 }, { name: 'Вера' }, { name: 'Ада', score: null }])?.value).toBe(8)
    expect(friendsScore([{ name: 'Вера' }])).toBeNull()
  })
  test('ноль на клавиатуре — десять', () => {
    expect(['1', '9', '0', 'a', 'Enter', '10'].map(digitScore)).toEqual([1, 9, 10, null, null, null])
  })
})
