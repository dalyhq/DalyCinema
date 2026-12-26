import { describe, expect, test } from 'bun:test'
import { keyBytes, PUSH_TOPICS, pushBarrier, type PushPlace, sameKey, withTopic } from '../app/utils/push'

const mac: PushPlace = { secure: true, push: true, ios: false, installed: false, permission: 'default' }
describe('можно ли включить уведомления', () => {
  test('обычный браузер', () => { expect(pushBarrier(mac)).toBeNull(); expect(pushBarrier({ ...mac, permission: 'granted' })).toBeNull(); expect(pushBarrier({ ...mac, permission: 'denied' })).toBe('denied') })
  test('iPhone — только с экрана «Домой»', () => { expect(pushBarrier({ ...mac, push: false, ios: true })).toBe('ios'); expect(pushBarrier({ ...mac, ios: true, installed: true })).toBeNull(); expect(pushBarrier({ ...mac, push: false, ios: true, installed: true })).toBe('none') })
  test('без https и без службы', () => { expect(pushBarrier({ ...mac, secure: false, push: false, ios: true })).toBe('http'); expect(pushBarrier({ ...mac, push: false })).toBe('none') })
})
test('виды выключаются вместе, незнакомые не теряются', () => {
  const mine = PUSH_TOPICS.find(x => x.id === 'mine')!.kinds
  const off = withTopic(['new-kind', 'approved'], mine, false)
  expect(off).toEqual(['new-kind', 'available', 'approved', 'declined'])
  expect(withTopic(off, mine, true)).toEqual(['new-kind'])
  const all = PUSH_TOPICS.flatMap(x => x.kinds)
  expect(new Set(all).size).toBe(all.length)
})
test('ключ сервера: base64url без добивки', () => {
  const key = keyBytes('-_8B')
  expect([...key]).toEqual([251, 255, 1])
  expect(sameKey(key.buffer, key)).toBe(true)
  expect(sameKey(null, key)).toBe(false)
  expect(sameKey(new Uint8Array([251, 255, 2]).buffer, key)).toBe(false)
})
