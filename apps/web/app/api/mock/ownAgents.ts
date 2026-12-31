import type { OwnAgents, OwnComputer } from '~/api/types'
import { ApiFailure } from '~/api/client'
import { hubOwn } from './hub'

/** ?computers=0…5 — сколько своих компьютеров; programs=none — сервер готовых программ не раздаёт */
const query = new URLSearchParams(location.search)
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const NAMES = ['Мак в гостиной', 'Ноутбук Анны', 'Мини-сервер', 'Рабочий', 'Старый ноутбук']
const one = (i: number): OwnComputer => ({ id: `c${i}`, name: NAMES[i % 5]!, version: '0.1.0', os: ['macos', 'windows', 'linux'][i % 3]!, main: false, online: i !== 1, createdAt: ago(9000), lastSeenAt: i === 1 ? ago(190) : ago(0), since: i === 1 ? null : ago(95), tookMs: i === 1 ? null : 14 + i })
let computers = Array.from({ length: Number(query.get('computers') ?? 2) }, (_, i) => one(i))
const programs: OwnAgents['programs'] = query.get('programs') === 'none'
  ? []
  : [{ os: 'windows', arch: 'x86_64', file: 'dalycinema-agent-windows-x86_64.exe', sizeBytes: 7_400_000 }, { os: 'linux', arch: 'x86_64', file: 'dalycinema-agent-linux-x86_64', sizeBytes: 8_100_000 }, { os: 'linux', arch: 'aarch64', file: 'dalycinema-agent-linux-aarch64', sizeBytes: 7_900_000 }]
const find = (id: string) => { const c = computers.find(c => c.id === id); if (!c) throw new ApiFailure(404, 'not_found', 'не найдено'); return c }

export const ownAgentRoutes: [string, RegExp, (m: string[], q: URLSearchParams, b: Record<string, unknown>) => unknown][] = [
  ['GET', /^\/me\/agents$/, (): OwnAgents => ({ allowed: true, max: 5, computers: [...computers].sort((a, b) => Number(b.main) - Number(a.main)), shared: { online: true, lastSeenAt: ago(0) }, programs, hub: hubOwn() })],
  ['POST', /^\/me\/agents\/code$/, () => ({ code: 'KQ7M2XPD', expiresAt: ago(-10) })],
  ['PATCH', /^\/me\/agents\/(.+)$/, (m, _, b) => { find(m[1]!); computers = computers.map(c => ({ ...c, main: !!b.main && c.id === m[1] })) }],
  ['DELETE', /^\/me\/agents\/(.+)$/, (m) => { find(m[1]!); computers = computers.filter(c => c.id !== m[1]) }],
]
