import { describe, expect, test } from 'bun:test'
import type { AudioTrack } from '../app/api/types'
import { sameAudio } from '../app/utils/tracks'
import { FAR_MS, joined, keeper, retryIn, roomPosition, serverClock, waitsFor } from '../app/utils/together'

const at = '2026-01-01T00:00:00.000Z'
const zero = Date.parse(at)
/** Плеер в воображении: идёт со своей скоростью, перемотка занимает `lag` мс */
function play(drift: number, o: { lag?: number, speed?: number, ms?: number } = {}) {
  const k = keeper()
  let d = drift
  let hold = 0
  let seeks = 0
  const log: { t: number, d: number, rate: number }[] = []
  for (let t = 0; t < (o.ms ?? 30_000); t += 250) {
    if (hold > 0) { const h = Math.min(hold, 250); hold -= h; d -= h; continue }
    const { rate, seek } = k.next(d, t)
    if (seek != null) { seeks++; d = seek; hold = o.lag ?? 0 }
    log.push({ t, d, rate })
    d += 250 * (rate * (o.speed ?? 1) - 1)
  }
  return { log, seeks, last: log.at(-1)! }
}

describe('часы сервера', () => {
  test('верим самому быстрому ответу', () => {
    const c = serverClock()
    c.pong(1000, 6200, 1400)
    c.pong(2000, 7010, 2020)
    expect(c.now(3000)).toBe(8000)
  })
  test('время строкой, мусор не в счёт', () => {
    const c = serverClock()
    c.pong(zero, new Date(zero + 5010).toISOString(), zero + 20)
    c.pong(zero, 'не время', zero + 1)
    c.pong(zero + 10, zero, zero)
    expect(c.now(zero)).toBe(zero + 5000)
  })
  test('без ответов — свои', () => expect(serverClock().now(5)).toBe(5))
})

describe('место комнаты', () => {
  test('идёт вместе со временем, на паузе стоит', () => {
    expect(roomPosition({ state: 'playing', positionMs: 1000, at, rate: 1 }, zero + 2500)).toBe(3500)
    expect(roomPosition({ state: 'paused', positionMs: 1000, at, rate: 1 }, zero + 2500)).toBe(1000)
  })
  test('с выбранной скоростью', () => {
    expect(roomPosition({ state: 'playing', positionMs: 1000, at, rate: 1.5 }, zero + 2000)).toBe(4000)
    expect(roomPosition({ state: 'paused', positionMs: 1000, at, rate: 1.5 }, zero + 2000)).toBe(1000)
  })
  test('не раньше отметки и не дальше конца', () => {
    expect(roomPosition({ state: 'playing', positionMs: 1000, at, rate: 1 }, zero - 400)).toBe(1000)
    expect(roomPosition({ state: 'playing', positionMs: 1000, at, rate: 1 }, zero + 9e6, 5000)).toBe(5000)
  })
})

describe('догоняем', () => {
  test('рядом — ничего не трогаем', () => expect(keeper().next(40, 0)).toEqual({ rate: 1 }))
  test('скорость не выходит за 0,97–1,03 и ведёт в нужную сторону', () => {
    for (const d of [-250, -120, -61, 61, 120, 250]) {
      const { rate, seek } = keeper().next(d, 0)
      expect(seek).toBeUndefined()
      expect(rate).toBeGreaterThanOrEqual(0.97)
      expect(rate).toBeLessThanOrEqual(1.03)
      expect(Math.sign(1 - rate)).toBe(Math.sign(d))
    }
  })
  test('небольшое расхождение сходится без перемоток', () => {
    for (const d of [-240, 240]) {
      const r = play(d)
      expect(r.seeks).toBe(0)
      expect(Math.abs(r.last.d)).toBeLessThan(60)
    }
  })
  test('большое — одной перемоткой', () => {
    const r = play(4000)
    expect(r.seeks).toBe(1)
    expect(Math.abs(r.last.d)).toBeLessThan(60)
  })
  test('медленная перемотка: учимся её задержке', () => {
    const r = play(-9000, { lag: 700 })
    expect(r.seeks).toBe(2)
    expect(r.log.filter(x => x.t > 2500).every(x => Math.abs(x.d) < 300)).toBe(true)
  })
  test('часы плеера спешат на 1% — держимся в пределах', () => {
    const r = play(0, { speed: 1.01, ms: 120_000 })
    expect(r.seeks).toBe(0)
    expect(Math.max(...r.log.map(x => Math.abs(x.d)))).toBeLessThan(FAR_MS)
  })
  test('после чужой перемотки ждём кадра', () => {
    const k = keeper()
    k.moved(1000)
    expect(k.next(900, 1200)).toEqual({ rate: 1 })
  })
})

test('повтор связи растёт и упирается в потолок', () => {
  expect(retryIn(0, 0.5)).toBe(500)
  expect(retryIn(3, 0.5)).toBe(4000)
  expect(retryIn(20, 0.5)).toBe(8000)
  expect(retryIn(20, 1)).toBeLessThanOrEqual(10_000)
})
test('кого ждём и кто пришёл', () => {
  const p = (id: string, ready: boolean) => ({ id, name: id, ready })
  expect(waitsFor({ state: 'paused', people: [p('a', false), p('b', false), p('c', true)] }, 'a')).toEqual(['b'])
  expect(waitsFor({ state: 'playing', people: [p('b', false)] })).toEqual([])
  expect(joined({ people: [p('a', true)] }, { people: [p('a', true), p('b', true)] })).toEqual(['b'])
})

test('озвучка комнаты в своей версии', () => {
  const a = (id: string, lang: string, studio: string | null, dubType: string) => ({ id, lang, langName: lang, studio, dubType, default: false }) as unknown as AudioTrack
  const want = { id: 'x', lang: 'ru', studio: 'Тихая студия', dubType: 'multi' as const }
  const list = [a('1', 'ja', null, 'original'), a('2', 'ru', 'Другая', 'multi'), a('3', 'ru', 'Тихая студия', 'multi')]
  expect(sameAudio(list, want)?.id).toBe('3')
  expect(sameAudio(list.slice(0, 2), want)?.id).toBe('2')
  expect(sameAudio(list.slice(0, 1), want)).toBeUndefined()
})
