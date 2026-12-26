import { describe, expect, test } from 'bun:test'
import { facetName, facetValue, filterCount, filterQuery, fullSettings, letterRow, rangeIds, readFilters, writeFilters } from '../app/utils/catalog'
import { readEvents } from '../app/utils/sse'
import type { Settings } from '../app/api/types'

describe('фильтры каталога', () => {
  const q = { genres: 'Драма,Нуар', yearFrom: '1990', yearTo: '1999', seen: 'inProgress', hdr: 'true', on: 'server' }
  const f = readFilters(q)
  test('адрес → состояние → адрес', () => {
    expect(f.genres).toEqual(['Драма', 'Нуар'])
    expect(f.studios).toEqual([])
    expect(f.hdr).toBe(true)
    const back = Object.fromEntries(Object.entries(writeFilters(f)).filter(([, v]) => v))
    expect(back).toEqual({ genres: 'Драма,Нуар', yearFrom: '1990', yearTo: '1999', seen: 'inProgress', hdr: 'true' })
  })
  test('просмотр уходит своим параметром', () => { expect(filterQuery(f)).toEqual({ genres: 'Драма,Нуар', yearFrom: '1990', yearTo: '1999', inProgress: 'true', hdr: 'true' }) })
  test('сервер без фильтров понимает один жанр и отрезок лет', () => { expect(filterQuery(readFilters({ genres: 'Драма,Нуар', yearFrom: '1990', seen: 'watched' }), true)).toEqual({ genre: 'Драма', year: '1990-2100', watched: 'true' }) })
  test('годы — один фильтр, жанры — каждый свой', () => { expect(filterCount(f)).toBe(5) })
  test('мусор в адресе не ломает', () => { expect(readFilters({ seen: 'всё', hdr: ['true', 'x'] }).seen).toBe('') })
  test('запятая внутри имени', () => {
    expect(facetName(facetValue('Warner, Bros.'))).toBe('Warner, Bros.')
    expect(facetValue('а,б')).not.toContain(',')
  })
})
test('буквы: сначала цифры, дальше по алфавиту', () => { expect(letterRow(['Я', 'А', '#', 'Б'])).toEqual(['#', 'А', 'Б', 'Я']) })
test('выделение с Shift — в обе стороны и без начала', () => {
  const all = ['a', 'b', 'c', 'd']
  expect(rangeIds(all, 'b', 'd')).toEqual(['b', 'c', 'd'])
  expect(rangeIds(all, 'd', 'c')).toEqual(['c', 'd'])
  expect(rangeIds(all, null, 'c')).toEqual(['c'])
  expect(rangeIds(all, 'x', 'c')).toEqual(['c'])
})
test('настройки старого сервера дополняются', () => {
  const s = fullSettings({ quality: 'original', player: { stillWatching: null } } as unknown as Settings)
  expect(s.player.stillWatching).toBeNull()
  expect(s.player.skipBackMs).toBe(10_000)
  expect(s.catalog).toEqual({ view: 'poster', size: 'm' })
})
describe('поток событий', () => {
  const feed = async (chunks: (string | Uint8Array)[]) => {
    const got: [string, string][] = []
    const body = new ReadableStream<Uint8Array>({ start(c) { for (const x of chunks) c.enqueue(typeof x === 'string' ? new TextEncoder().encode(x) : x); c.close() } })
    await readEvents(body, (e, d) => got.push([e, d]))
    return got
  }
  test('событие, разрезанное посередине', async () => { expect(await feed(['event: sta', 'rt\ndata: {"a"', ':1}\n', '\nevent: end\ndata: {}\n\n'])).toEqual([['start', '{"a":1}'], ['end', '{}']]) })
  test('\\r\\n на стыке кусков, комментарии и хвост без пустой строки', async () => { expect(await feed([': ping\r\n\r', '\nevent: items\r\ndata: 1\r\ndata: 2\r', '\n'])).toEqual([['items', '1\n2']]) })
  test('буква, разрезанная между кусками', async () => { const b = new TextEncoder().encode('data: ё\n\n'); expect(await feed([b.slice(0, 7), b.slice(7)])).toEqual([['message', 'ё']]) })
})
