import type { PushAdmin, PushDevice, PushState } from '~/api/types'

/** ?push=on — включены здесь и на телефоне; иначе ещё нигде. ?apple=1 — ключ Apple вставлен */
const flags = new URLSearchParams(location.search)
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const here: PushDevice = { id: '1', name: 'Chrome, Mac', platform: 'web', current: true, lastSeenAt: ago(0), error: null }
let devices: PushDevice[] = flags.get('push') === 'on' ? [here, { id: '3', name: 'Safari, iPhone', platform: 'web', current: false, lastSeenAt: ago(95), error: null }] : []
let key: PushAdmin['key'] = flags.get('apple') ? { keyId: 'ABC1234567', teamId: 'TEAM123456', error: null } : null

export const pushRoutes: [string, RegExp, (m: string[], q: URLSearchParams, b: Record<string, string>) => unknown][] = [
  ['GET', /^\/me\/push$/, (): PushState => ({ key: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', apple: !!key, devices })],
  ['PUT', /^\/me\/push$/, () => { devices = [here, ...devices.filter(d => !d.current)] }],
  ['POST', /^\/me\/push\/test$/, () => ({ ok: true })],
  ['DELETE', /^\/me\/push\/(.+)$/, (m) => { devices = devices.filter(d => d.id !== m[1]) }],
  ['GET', /^\/admin\/push$/, (): PushAdmin => ({ web: 4, apple: key ? 2 : 0, key })],
  ['PUT', /^\/admin\/push\/apple$/, (_, __, b) => { key = { keyId: b.keyId!, teamId: b.teamId!, error: null } }],
  ['DELETE', /^\/admin\/push\/apple$/, () => { key = null }],
]
