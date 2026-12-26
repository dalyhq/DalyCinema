import { expect, test } from 'bun:test'
import { isLongAgo, minuteOf } from '../app/utils/recall'

test('напоминание заметнее после двух недель', () => {
  const now = Date.parse('2026-12-23T12:00:00Z')
  expect([isLongAgo('2026-12-10T12:00:00Z', now), isLongAgo('2026-12-09T11:00:00Z', now)]).toEqual([false, true])
})
test('минута остановки считается с первой', () => {
  expect([20_000, 60_000, 11 * 60_000 + 30_000].map(minuteOf)).toEqual([1, 2, 12])
})
