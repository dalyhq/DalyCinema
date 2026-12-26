import { describe, expect, test } from 'bun:test'
import { isSearching, mergeRows, nextSources, rankRows } from '../app/utils/stream'

const key = (x: { id: string }) => x.id
describe('живой поиск', () => {
  test('новое — в конец, повтор — на своё место, исходный список цел', () => {
    const a = [{ id: 'a', v: 1 }, { id: 'b', v: 1 }]
    expect(mergeRows(a, [{ id: 'c', v: 2 }, { id: 'a', v: 2 }, { id: 'c', v: 3 }], key)).toEqual([{ id: 'a', v: 2 }, { id: 'b', v: 1 }, { id: 'c', v: 3 }])
    expect(a[0]!.v).toBe(1)
  })
  test('порядок сервера, незнакомые — следом', () => { expect(rankRows([{ id: 'x' }, { id: 'a' }, { id: 'y' }, { id: 'b' }], ['b', 'a'], key).map(key)).toEqual(['b', 'a', 'x', 'y']) })
  test('источник ищет, медлит, отвечает; кто промолчал до конца — не ответил', () => {
    let s = nextSources([], { event: 'start', data: { sources: [{ id: '1', name: 'Один' }, { id: '2', name: 'Два' }] } })
    expect(s.every(isSearching)).toBe(true)
    s = nextSources(s, { event: 'source', data: { id: '1', state: 'done', count: 3, tookMs: 400 } })
    s = nextSources(s, { event: 'source', data: { id: '2', state: 'slow', count: 0, tookMs: 0 } })
    expect(s.map(isSearching)).toEqual([false, true])
    expect(nextSources(s, { event: 'end', data: { total: 3 } }).map(x => x.state)).toEqual(['done', 'failed'])
  })
})
