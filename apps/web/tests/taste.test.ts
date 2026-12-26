import { describe, expect, test } from 'bun:test'
import type { DiscoverItem, Impression, TitleCard } from '../app/api/types'
import { type Box, nextBox } from '../app/utils/arrows'
import { impressionQueue, isPersonal, tasteKeys, tasteTarget, wantsMeaning } from '../app/utils/taste'

const wide = { provider: 'tmdb', id: 7, kind: 'movie', titleId: null } as unknown as DiscoverItem
const own = { id: 't1', kind: 'movie' } as unknown as TitleCard
const wait = (ms: number) => new Promise(ok => setTimeout(ok, ms))
const shown = (id: string, shelf = 'for-you'): Impression => ({ titleId: id, shelf, place: 0, event: 'shown' })

describe('рекомендации: о чём говорим', () => {
  test('свой тайтл — по id, чужой — по номеру в базе', () => {
    expect(tasteTarget(own)).toEqual({ titleId: 't1' })
    expect(tasteTarget(wide)).toEqual({ external: { source: 'tmdb', id: 7, kind: 'movie' } })
    expect(tasteTarget(wide, 't9')).toEqual({ titleId: 't9' })
  })
  test('ответ о заведённом тайтле виден и на витрине', () => {
    expect(tasteKeys(wide)).toEqual(['tmdb-movie-7'])
    expect(tasteKeys(wide, 't9')).toEqual(['t9', 'tmdb-movie-7'])
  })
  test('личные полки узнаём и с хвостом', () => {
    for (const s of ['for-you', 'because-12', 'mood', 'mood:3', 'again', 'series-whole']) expect(isPersonal(s)).toBe(true)
    for (const s of ['popular', 'moody', 'new', 'series-new']) expect(isPersonal(s)).toBe(false)
  })
  test('по смыслу ищем, когда обычный ответ пуст или беден', () => {
    expect(wantsMeaning('марс', 0)).toBe(true)
    expect(wantsMeaning('марс', 1)).toBe(false)
    expect(wantsMeaning('парень застрял на марсе', 2)).toBe(true)
    expect(wantsMeaning('парень застрял на марсе', 3)).toBe(false)
    expect(wantsMeaning('ма', 0)).toBe(false)
  })
})

describe('показы', () => {
  test('уходят одной пачкой, повтор того же не считается', async () => {
    const sent: Impression[][] = []
    const q = impressionQueue(async b => sent.push(b), { every: 10 })
    q.add(shown('a')); q.add(shown('b')); q.add(shown('a')); q.add(shown('a', 'gems'))
    expect(sent).toHaveLength(0)
    await wait(25)
    expect(sent.map(b => b.length)).toEqual([3])
  })
  test('больше сотни — несколькими пачками', async () => {
    const sent: number[] = []
    const q = impressionQueue(async b => sent.push(b.length), { every: 5, max: 100 })
    for (let i = 0; i < 230; i++) q.add(shown(`t${i}`))
    await wait(50)
    expect(sent).toEqual([100, 100, 30])
  })
  test('при уходе остаток отправляется сразу и второй раз не уходит', async () => {
    const sent: number[] = []
    const beacon: number[] = []
    const q = impressionQueue(async b => sent.push(b.length), { every: 10 })
    q.add(shown('a')); q.add({ ...shown('a'), event: 'opened' })
    q.leave(b => beacon.push(b.length))
    await wait(25)
    expect([beacon, sent]).toEqual([[2], []])
  })
  test('старый сервер ответил 404 — больше не беспокоим', async () => {
    let calls = 0
    const q = impressionQueue(async () => { calls++; throw Object.assign(new Error('нет'), { status: 404 }) }, { every: 5 })
    q.add(shown('a')); await wait(15)
    q.add(shown('b')); await wait(15)
    expect(calls).toBe(1)
  })
})

describe('стрелки пульта', () => {
  const box = (left: number, top: number, w = 100, h = 150): Box => ({ left, top, right: left + w, bottom: top + h })
  const grid = [box(0, 0), box(110, 0), box(220, 0), box(0, 200), box(110, 200), box(220, 200)]
  test('вбок — по своему ряду, вниз — под собой', () => {
    expect(nextBox(grid[0]!, grid, 'right')).toBe(1)
    expect(nextBox(grid[2]!, grid, 'left')).toBe(1)
    expect(nextBox(grid[1]!, grid, 'down')).toBe(4)
    expect(nextBox(grid[5]!, grid, 'up')).toBe(2)
  })
  test('у края идти некуда', () => {
    expect(nextBox(grid[2]!, grid, 'right')).toBe(-1)
    expect(nextBox(grid[0]!, grid, 'up')).toBe(-1)
  })
})
