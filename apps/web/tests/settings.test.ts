import { describe, expect, test } from 'bun:test'
import type { TitleCard } from '../app/api/types'
import { dateBy } from '../app/utils/format'
import { findSettings, SETTINGS_PARTS, SETTINGS_ROWS } from '../app/utils/settingsMap'
import { arrangeRows, type HomeRow, orderRows } from '../app/utils/shelves'

const row = (id: string, ...watched: boolean[]) => ({ id, kind: 'titles', title: id, items: watched.map((w, i) => ({ id: `${id}${i}`, watched: w }) as TitleCard) }) as HomeRow
const home = { sections: [{ id: 'c', hidden: false }, { id: 'a', hidden: true }], hideWatched: false, rows: [] }
describe('полки главной', () => {
  test('свой порядок впереди, незнакомые — в конце', () => { expect(orderRows([row('a'), row('b'), row('c'), row('d')], home.sections).map(r => r.id)).toEqual(['c', 'a', 'b', 'd']) })
  test('спрятанной полки нет', () => { expect(arrangeRows([row('a', false), row('b', false), row('c', false)], home).map(r => r.id)).toEqual(['c', 'b']) })
  test('без просмотренного: пустая полка уходит, «Мой список» не режется', () => {
    const out = arrangeRows([row('b', true, false), row('d', true), row('list', true)], { ...home, sections: [], hideWatched: true })
    expect(out.map(r => [r.id, r.items.length])).toEqual([['b', 1], ['list', 1]])
  })
})
describe('поиск настройки', () => {
  const rows = [{ label: 'Просмотр подряд', where: 'Главная' }, { label: 'Шаг вперёд', where: 'Просмотр' }]
  test('слова в любом порядке, ё — как е', () => { expect(findSettings(rows, 'просмотр ВПЕРЕД')).toEqual([rows[1]!]); expect(findSettings(rows, 'просмотр')).toEqual([rows[0]!]); expect(findSettings(rows, '  ')).toEqual([]) })
  test('в каждом разделе есть что искать, имена не повторяются', () => {
    for (const p of SETTINGS_PARTS) expect(SETTINGS_ROWS.some(r => r.part === p)).toBe(true)
    expect(new Set(SETTINGS_ROWS.map(r => r.id)).size).toBe(SETTINGS_ROWS.length)
  })
})
test('дата цифрами', () => {
  const d = new Date(2026, 11, 7)
  expect([dateBy(d, 'dmy'), dateBy(d, 'mdy'), dateBy(d, 'ymd'), dateBy(d, 'dmy', false)]).toEqual(['07.12.2026', '12/07/2026', '2026-12-07', '07.12'])
})
