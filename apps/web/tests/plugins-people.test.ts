import { describe, expect, test } from 'bun:test'
import type { PluginAccount } from '../app/api/types'
import { accountMood, waysOf } from '../app/utils/plugacc'
import { pagePlace } from '../app/utils/plugpage'

const NOW = Date.parse('2026-12-23T00:00:00Z')
const with_ = (a: Partial<PluginAccount>): PluginAccount => ({ way: 'cookie', state: 'connected', ...a })

describe('аккаунт на сайте плагина', () => {
  test('своего нет: общий или никакого', () => {
    expect(accountMood({ account: with_({ state: 'none' }), shared: true }, NOW)).toBe('shared')
    expect(accountMood({ account: null }, NOW)).toBe('none')
  })
  test('личный: выключен, работает без входа или ждёт его', () => {
    const own = { own: true, enabled: true, account: with_({ state: 'none' }) }
    expect(accountMood({ ...own, needsAccount: true }, NOW)).toBe('none')
    expect(accountMood({ ...own, needsAccount: false }, NOW)).toBe('works')
    expect(accountMood({ ...own, enabled: false, account: with_({}) }, NOW)).toBe('off')
  })
  test('скоро кончится — предупреждаем за три дня, а просьба войти важнее', () => {
    expect(accountMood({ account: with_({ endsAt: '2026-12-25T00:00:00Z' }) }, NOW)).toBe('soon')
    expect(accountMood({ account: with_({ endsAt: '2027-02-01T00:00:00Z' }) }, NOW)).toBe('connected')
    expect(accountMood({ account: with_({ state: 'login', endsAt: '2026-12-24T00:00:00Z' }) }, NOW)).toBe('login')
  })
  test('«без входа» — не способ, который выбирают', () => {
    expect(waysOf({ for: 'any', ways: [{ kind: 'none' }, { kind: 'token' }] }).map(w => w.kind)).toEqual(['token'])
    expect(waysOf(null)).toEqual([])
  })
})
test('страница в памяти своя у пути, запроса и номера', () => {
  const all = [{ path: '' }, { path: 'a' }, { path: 'a', q: 'б' }, { path: 'a', q: 'б', page: 2 }].map(p => pagePlace('x', p))
  expect(new Set(all).size).toBe(4)
  expect(pagePlace('x', { path: 'a', page: 1 })).toBe(pagePlace('x', { path: 'a' }))
})
