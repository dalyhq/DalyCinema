import type { HubAgent, HubComputer, HubState, Soundtrack } from '~/api/types'
import { ApiFailure } from '~/api/client'

/** ?hub=on — подключён, silent — давно молчит, denied — нас больше не признаёт, env — подключён настройками сервера,
 *  empty — компьютера в нём ещё нет, away — компьютер не на связи; без параметра Хаба нет, но подключить его можно */
const mode = new URLSearchParams(location.search).get('hub')
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const home = { name: 'Дом на Липовой', url: 'https://hub.example.org' }
const former = [{ issuer: 'https://id.example.org', people: 12, known: 11, conflicts: 0 }]
const none: HubState = { connected: false, source: null, hub: null, former: [], moved: [], agent: null }

const silent = mode === 'silent' || mode === 'denied'
const computer = (name: string): HubComputer | null => (mode === 'empty' ? null : { name, online: mode !== 'away', homeNetwork: false })
const joined = (state: 'ok' | 'silent' | 'denied'): HubState => ({
  connected: true, source: mode === 'env' ? 'env' : 'code', former: silent ? former.map(f => ({ ...f, known: null })) : former, moved: [],
  hub: { ...home, pairedAt: ago(60 * 24 * 9), lastSeenAt: silent ? ago(190) : ago(1), state },
  agent: silent ? null : { own: null, shared: computer('Мини-сервер') },
})
let hub: HubState = mode ? joined(mode === 'silent' || mode === 'denied' ? mode : 'ok') : none

const agentOf = (name: string): HubAgent | null => (hub.connected ? { ...home, known: !silent, computer: silent ? null : computer(name) } : null)
export const hubShared = () => agentOf('Мини-сервер')
export const hubOwn = () => agentOf('Мак в гостиной')
/** Хаб встаёт на место прежнего центра входа */
export const hubMethods = () => (hub.connected ? { oidc: { name: home.name }, hub: home } : {})

const score: Soundtrack = { id: 'al7', playlist: false, title: 'Станция Сайто (Original Soundtrack)', artist: 'Мэй Аояма', year: 2024, trackCount: 24, appUrl: 'dalywave://album/al7', webUrl: 'https://wave.example.org/album/al7' }

export const hubRoutes: [string, RegExp, (m: string[], q: URLSearchParams, b: Record<string, unknown>) => unknown][] = [
  ['GET', /^\/admin\/hub$/, () => hub],
  ['POST', /^\/admin\/hub\/pair$/, (_, __, b) => {
    if (!/^https?:\/\/[^/]/.test(String(b.url))) throw new ApiFailure(400, 'bad_url', 'Нужен полный адрес DalyHub: https://…')
    if (!/^(PAIR-?)?[A-Z0-9]{4}[- ]?[A-Z0-9]{4}$/i.test(String(b.code).trim())) throw new ApiFailure(400, 'bad_code', 'DalyHub не принял код. Возьмите новый: он живёт недолго и срабатывает один раз')
    return (hub = joined('ok'))
  }],
  ['POST', /^\/admin\/hub\/move$/, () => { hub = { ...hub, former: [], moved: [{ issuer: former[0]!.issuer, people: 11, at: ago(0) }] }; return { moved: 11, left: 1, conflicts: 0 } }],
  ['DELETE', /^\/admin\/hub$/, () => { hub = none }],
  ['GET', /^\/titles\/([^/]+)\/soundtrack$/, m => ({ soundtrack: hub.connected && !silent && m[1] === 'saito' ? score : null })],
]
