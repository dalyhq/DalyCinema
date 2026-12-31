import { describe, expect, test } from 'bun:test'
import type { HomeAgentState, HubAgent } from '../app/api/types'
import { ADMIN_GROUPS, adminGroups, adminPageOf } from '../app/utils/adminMap'
import { formerNote, hostOf, hubPage, movable } from '../app/utils/hub'
import { agentOnline, agentReady } from '../app/utils/ownAgent'

const former = (known: number | null, conflicts = 0) => ({ issuer: 'https://id.example.org', people: 12, known, conflicts })
describe('люди прежнего центра входа', () => {
  test('переводим только тех, кого Хаб знает и у кого нет второго аккаунта', () => {
    expect([former(11), former(11, 2), former(2, 2), former(0), former(null)].map(movable)).toEqual([11, 9, 0, 0, 0])
    expect([former(11), former(2, 2), former(0), former(null)].map(formerNote)).toEqual(['ready', 'twins', 'strangers', 'unknown'])
  })
  test('центр называем по адресу сайта', () => {
    expect([hostOf('https://id.example.org/realms/home'), hostOf('не адрес')]).toEqual(['id.example.org', 'не адрес'])
    expect(hubPage('https://hub.example.org/', 'manage/agent')).toBe('https://hub.example.org/manage/agent')
  })
})

describe('домашний компьютер из Хаба', () => {
  const agent = (o: Partial<HomeAgentState> = {}): HomeAgentState => ({ token: null, online: false, host: null, version: null, os: null, homeNetwork: false, thisComputer: false, since: null, tookMs: null, ...o })
  const hub = (o: Partial<HubAgent> = {}): HubAgent => ({ name: 'Дом', url: 'https://hub.example.org', known: true, computer: { name: 'Стол', online: true, homeNetwork: false }, ...o })
  test('без Хаба решает подключённый здесь', () => {
    expect([agentReady(agent()), agentOnline(agent())]).toEqual([false, false])
    expect([agentReady(agent({ token: { id: 't', createdAt: '', lastSeenAt: null } })), agentOnline(agent({ online: true, hub: null }))]).toEqual([true, true])
  })
  test('компьютер Хаба заменяет токен', () => {
    expect([agentReady(agent({ hub: hub() })), agentOnline(agent({ hub: hub() }))]).toEqual([true, true])
    expect([agentReady(agent({ hub: hub({ computer: null }) })), agentOnline(agent({ hub: hub({ computer: null }) }))]).toEqual([false, false])
  })
  test('Хаб молчит: настроенное не запираем, но и на связи не считаем', () => {
    const a = agent({ hub: hub({ known: false, computer: null }) })
    expect([agentReady(a), agentOnline(a)]).toEqual([true, false])
  })
})

test('страница есть в меню и без загрузок', () => {
  for (const groups of [ADMIN_GROUPS, adminGroups(false)]) expect(adminPageOf('/admin/hub', groups)?.page.id).toBe('hub')
})
