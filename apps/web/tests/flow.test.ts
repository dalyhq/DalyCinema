import { describe, expect, test } from 'bun:test'
import type { FlowDetails } from '../app/api/types'
import { flowText, perSec, worstOf } from '../app/utils/flow'

describe('журнал передачи', () => {
  test('главная беда и её доля', () => {
    expect(worstOf({ smooth: 6, trouble: { net: 1, screen: 3 } })).toEqual({ kind: 'screen', share: 0.3 })
    expect(worstOf({ smooth: 9, trouble: {} })).toBeNull()
  })
  test('кадры считаются за время, пока видео шло', () => {
    expect(perSec(120, 5000)).toBe(24)
    expect(perSec(3, 200)).toBeNull()
    expect(perSec(null, 9000)).toBeNull()
  })
  test('отчёт для разбора: по порядку и без названия фильма', () => {
    const d = {
      flow: { id: 'f', userId: 'u', userName: 'Лев', title: 'Тихий фильм', platform: 'web', device: 'Chrome, Windows', way: { video: 'copy' }, about: null, smooth: 0, trouble: { screen: 1 }, startedAt: '2026-01-01T10:00:00Z', lastAt: '2026-01-01T10:00:10Z' },
      lines: [
        { at: '2026-01-01T10:00:10Z', positionMs: 10_000, trouble: 'screen', health: { ms: 10_000, playedMs: 10_000, frames: 240, dropped: 0, shown: 31, stalls: 0, stallMs: 0, seeks: 0, hidden: false }, served: { parts: 2, bytes: 9e6, waitMs: 40, failed: 0 } },
        { at: '2026-01-01T10:00:02Z', positionMs: 0, note: 'slowPart', part: 'v/0.m4s', ms: 4100 },
      ],
    } as unknown as FlowDetails
    const t = flowText(d)
    expect(t.indexOf('slowPart')).toBeLessThan(t.indexOf('shown=3.1'))
    expect(t).toContain('decoded=24.0 dropped=0')
    expect(t).not.toContain('Тихий фильм')
    expect(t).not.toContain('Лев')
  })
})
