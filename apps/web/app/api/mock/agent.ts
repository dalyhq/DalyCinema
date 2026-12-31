import type { HomeAgentState } from '~/api/types'
import { hubShared } from './hub'

/** ?agent=none — не настроен, fresh — токен есть, а агент ещё не приходил, offline — не на связи; иначе на связи */
const mode = new URLSearchParams(location.search).get('agent') ?? 'online'
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const shut = { online: false, homeNetwork: false, thisComputer: false, since: null, tookMs: null }
const nobody: HomeAgentState = { ...shut, token: null, host: null, version: null, os: null }
const known = { host: 'Мак в гостиной', version: '0.1.0', os: 'macos' }
const token = { id: 't1', createdAt: ago(60 * 24 * 12), lastSeenAt: mode === 'offline' ? ago(190) : mode === 'fresh' ? null : ago(0) }
let agent: HomeAgentState = mode === 'none'
  ? nobody
  : mode === 'fresh'
    ? { ...nobody, token }
    : mode === 'offline' ? { ...shut, token, ...known } : { token, ...known, online: true, homeNetwork: false, thisComputer: false, since: ago(95), tookMs: 14 }
/** Ходит ли через агента кто-то из выдуманных источников и плагинов */
export const viaAgent = mode !== 'none' && mode !== 'fresh'

export const agentRoutes: [string, RegExp, () => unknown][] = [
  ['GET', /^\/admin\/agent$/, () => ({ ...agent, hub: hubShared() })],
  ['POST', /^\/admin\/agent\/token$/, () => { agent = { ...nobody, token: { id: `t${Date.now()}`, createdAt: ago(0), lastSeenAt: null } }; return { id: agent.token!.id, token: 'dca_example_only_4b1f77c2e9d05a63' } }],
  ['DELETE', /^\/admin\/agent\/token$/, () => { agent = nobody }],
]
