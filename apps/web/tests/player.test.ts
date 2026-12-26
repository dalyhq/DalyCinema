import { describe, expect, test } from 'bun:test'
import type { PlaylistItem } from '../app/api/types'
import { neighbour, shuffled } from '../app/utils/queue'
import { addLines } from '../app/utils/together'

const it = (key: string, available = true) => ({ key, titleId: key, name: key, positionMs: 0, watched: false, available }) as PlaylistItem
describe('очередь', () => {
  const q = [it('a'), it('b', false), it('c')]
  test('недоступное пропускаем', () => { expect(neighbour(q, 'a', 1, 'off')?.key).toBe('c'); expect(neighbour(q, 'c', -1, 'off')?.key).toBe('a') })
  test('в конце — ничего, с повтором — сначала', () => { expect(neighbour(q, 'c', 1, 'off')).toBeNull(); expect(neighbour(q, 'c', 1, 'all')?.key).toBe('a') })
  test('одно в очереди не ведёт само в себя', () => { expect(neighbour([it('a')], 'a', 1, 'all')).toBeNull() })
  test('неизвестное место', () => { expect(neighbour(q, 'x', 1, 'all')).toBeNull(); expect(neighbour([], null, 1, 'off')).toBeNull() })
  test('перемешивание держит идущее первым и ничего не теряет', () => {
    const list = Array.from({ length: 30 }, (_, i) => i)
    const out = shuffled(list, 7)
    expect(out[0]).toBe(7)
    expect([...out].sort((a, b) => a - b)).toEqual(list)
    expect(shuffled(list, -1)).toHaveLength(30)
  })
})

describe('чат комнаты', () => {
  const line = (id: string) => ({ id, by: 'u', name: 'Ника', text: id, at: '2026-01-01T00:00:00Z' })
  test('после обрыва связи разговор приходит целиком и не двоится', () => {
    const was = [line('1'), line('2')]
    expect(addLines(was, [line('1'), line('2'), line('3')]).map(m => m.id)).toEqual(['1', '2', '3'])
    expect(addLines(was, [line('2')])).toBe(was)
    expect(addLines([line('3')], [line('2')]).map(m => m.id)).toEqual(['2', '3'])
  })
})
