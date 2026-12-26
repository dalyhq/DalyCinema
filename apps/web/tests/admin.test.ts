import { describe, expect, test } from 'bun:test'
import { ADMIN_GROUPS, SETTINGS, adminGroups, adminPageOf, nest, pick, settingId, waitingByPage } from '../app/utils/adminMap'
import { findIn, swapLayout } from '../app/utils/find'
import { accessOf, takesOffline, wayHere, waysHere, wayOf, withRole, withWay } from '../app/utils/people'
import { qrMatrix } from '../app/utils/qr'

describe('карта управления', () => {
  test('страница находится по самому длинному совпадению', () => {
    expect(adminPageOf('/admin')?.page.id).toBe('overview')
    expect(adminPageOf('/admin/people/u3')?.page.id).toBe('people')
    expect(adminPageOf('/admin/people/invites')?.page.id).toBe('invites')
    expect(adminPageOf('/admin/plugins/catalog')?.group.id).toBe('plugins')
    expect(adminPageOf('/requests')).toBeNull()
  })
  test('числа в меню складываются по ссылкам, заявки к управлению не относятся', () => {
    expect(waitingByPage([{ link: '/admin/people?status=waiting', count: 2 }, { link: '/admin/system', count: 0 }, { link: '/admin/system#disk', count: 1 }, { link: '/requests', count: 3 }])).toEqual({ people: 2, system: 2 })
  })
  test('адреса и настройки не повторяются', () => {
    const to = ADMIN_GROUPS.flatMap(g => g.pages.map(p => p.to))
    expect(new Set(to).size).toBe(to.length)
    expect(new Set(SETTINGS.map(settingId)).size).toBe(SETTINGS.length)
  })
  test('вложенная настройка читается и правится частично', () => {
    expect(pick({ playback: { crf: 21 } }, 'playback.crf')).toBe(21)
    expect(pick({}, 'playback.crf')).toBeUndefined()
    expect(nest('playback.crf', 18)).toEqual({ playback: { crf: 18 } })
  })
})
describe('поиск', () => {
  const items = [{ name: 'Плагины' }, { name: 'Ключ TMDB', more: 'постеры описания' }, { name: 'Чёрный список' }]
  test('начало слова, другие слова, ё', () => {
    expect(findIn(items, 'плаг').map(x => x.name)).toEqual(['Плагины'])
    expect(findIn(items, 'постеры ключ').map(x => x.name)).toEqual(['Ключ TMDB'])
    expect(findIn(items, 'черный').map(x => x.name)).toEqual(['Чёрный список'])
  })
  test('чужая раскладка', () => {
    expect(swapLayout('gkfuby')).toBe('плагин')
    expect(findIn(items, 'gkfuby').map(x => x.name)).toEqual(['Плагины'])
  })
})
describe('QR-код', () => {
  const at = (m: boolean[][], x: number, y: number) => Array.from({ length: 7 }, (_, j) => Array.from({ length: 7 }, (_, i) => (m[y + j]![x + i] ? '1' : '0')).join('')).join('/')
  const EYE = '1111111/1000001/1011101/1011101/1011101/1000001/1111111'
  test('размер растёт с длиной, метки на трёх углах', () => {
    for (const [len, size] of [[14, 21], [15, 25], [62, 33], [122, 45], [213, 57]] as const) {
      const m = qrMatrix('x'.repeat(len))!
      expect(m.length).toBe(size)
      expect([at(m, 0, 0), at(m, size - 7, 0), at(m, 0, size - 7)]).toEqual([EYE, EYE, EYE])
    }
  })
  test('слишком длинное не рисуем', () => { expect(qrMatrix('x'.repeat(214))).toBeNull() })
})

describe('чего нет на сервере', () => {
  const plain = accessOf({ limits: { streams: 2, height: null, transcode: true, requestsPerWeek: 3, autoApprove: false, downloadsGb: null, download: false } })
  test('способ читается из ролей и пределов', () => {
    expect(wayOf(plain)).toBe('ask')
    expect(wayOf({ ...plain, limits: { ...plain.limits, autoApprove: true } })).toBe('auto')
    expect(wayOf({ ...plain, limits: { ...plain.limits, requestsPerWeek: 0 } })).toBe('none')
    expect(wayOf({ ...plain, roles: ['viewer', 'finder'] })).toBe('self')
    expect(wayOf({ ...plain, roles: ['downloader'] })).toBe('self')
  })
  test('туда и обратно, остальное не меняется', () => {
    for (const w of ['none', 'ask', 'auto', 'self'] as const) {
      const next = withWay({ ...plain, roles: ['viewer', 'approver'] }, w)
      expect(wayOf(next)).toBe(w)
      expect(next.roles).toContain('approver')
      expect(next.limits.streams).toBe(2)
    }
    expect(withWay({ ...plain, limits: { ...plain.limits, requestsPerWeek: 0 } }, 'ask').limits.requestsPerWeek).toBeNull()
    expect(withWay({ ...plain, roles: ['viewer', 'downloader'] }, 'ask').roles).toEqual(['viewer'])
  })
  test('право не удваивается', () => expect(withRole(['viewer', 'finder'], 'finder', true)).toEqual(['viewer', 'finder']))
})
test('скачивать для просмотра без сети открыто тем, кто смотрит без ограничений, пока не решил администратор', () => {
  const free = accessOf({})
  const limits = (more: object) => ({ ...free, limits: { ...free.limits, ...more } })
  expect(takesOffline(free)).toBe(true)
  expect(takesOffline({ ...free, maxAge: 12 })).toBe(false)
  expect(takesOffline(limits({ streams: 1 }))).toBe(false)
  expect(takesOffline(limits({ streams: 1, offline: true }))).toBe(true)
  expect(takesOffline(limits({ offline: false }))).toBe(false)
  expect(takesOffline({ ...limits({ offline: false }), roles: ['admin'] })).toBe(true)
})
describe('части сервера', () => {
  test('без загрузок в управлении нет их страниц, а агент переезжает к серверу', () => {
    const all = adminGroups(false)
    const ids = all.flatMap(g => g.pages.map(p => p.id))
    for (const id of ['sources', 'profiles', 'blocklist', 'missing', 'history', 'downloads']) expect(ids).not.toContain(id)
    expect(adminPageOf('/admin/agent', all)?.group.id).toBe('server')
    expect(adminPageOf('/admin/sources/new', all)).toBeNull()
    expect(adminGroups(true)).toBe(ADMIN_GROUPS)
  })
  test('способ получить недостающее — только из того, что есть', () => {
    expect([waysHere(true, true).length, waysHere(true, false), waysHere(false, true), waysHere(false, false)]).toEqual([4, ['none', 'self'], ['none', 'ask', 'auto'], []])
    const friend = accessOf({ roles: ['viewer', 'finder'] })
    expect([wayHere(friend, true, true), wayHere(friend, false, true), wayHere(friend, false, false), wayHere(accessOf({}), true, false)]).toEqual(['self', 'ask', 'none', 'none'])
  })
})
