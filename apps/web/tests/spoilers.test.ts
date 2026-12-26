import { describe, expect, test } from 'bun:test'
import { fullSettings } from '../app/utils/catalog'
import { bareNote, isUnseen } from '../app/utils/spoilers'
import type { Settings } from '../app/api/types'

describe('без спойлеров', () => {
  test('прячем только то, чего человек не начинал', () => {
    expect(isUnseen({ watched: false, positionMs: 0 })).toBe(true)
    expect(isUnseen({ watched: false, positionMs: 1000 })).toBe(false)
    expect(isUnseen({ watched: true, positionMs: 0 })).toBe(false)
  })
  test('в подписи пункта остаётся номер', () => {
    expect(bareNote('S2E11 · Река · и берег')).toBe('S2E11')
    expect([bareNote('S2E11'), bareNote('2021'), bareNote(null)]).toEqual(['S2E11', '2021', undefined])
  })
  test('прежний сервер настройки не знает — выключено', () => { expect(fullSettings({} as Settings).noSpoilers).toBe(false) })
})
