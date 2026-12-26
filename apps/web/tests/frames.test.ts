import { expect, test } from 'bun:test'
import { boardPlace } from '../app/utils/markers'

const sheets = { columns: 5, rows: 5, intervalMs: 10_000, count: 60 }
test('место на листе', () => {
  expect(boardPlace(sheets, 0)).toEqual({ sheet: 0, i: 0 })
  expect(boardPlace(sheets, 259_999)).toEqual({ sheet: 1, i: 0 })
  expect(boardPlace(sheets, 1e9)).toEqual({ sheet: 2, i: 9 })
  expect(boardPlace(sheets, -5)).toEqual({ sheet: 0, i: 0 })
})
test('пока раздача качается, кадр — это лист', () => {
  expect(boardPlace({ ...sheets, columns: 1, rows: 1 }, 31_000)).toEqual({ sheet: 3, i: 0 })
})
