// Мок: части сервера, вход без провайдера, жалобы и блокировка.
// `?parts=off` — загрузки и заявки выключены, `?ways=demo|local|both` — чем входят (вместе с `?role=guest`),
// `?last=1` — единственный администратор, `?temp=1` — вошёл гость, `?reports=none` — жалоб нет,
// `?problems=server` — сообщения о проблемах остаются на сервере
import type { AuthMethods, Blocked, Me, Problem, Report } from '../types'
import { ApiFailure } from '../client'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]
interface Ctx { flags: URLSearchParams, me: Me, /** все, кого мок знает по имени */ name: (id: string) => string, /** дружба кончилась */ part: (id: string) => void }

export function storeMock({ flags, me, name, part }: Ctx) {
  const off = flags.get('parts') === 'off'
  const ways = flags.get('ways')
  const temp = flags.has('temp')
  Object.assign(me, {
    features: { downloads: !off, requests: !off, catalogs: !off, anime: !off }, canDelete: !flags.has('last'), safety: true, problems: temp ? null : flags.get('problems') === 'server' ? 'server' : 'developers', errors: flags.has('errors'), guest: temp,
    ...(off && { roles: me.roles.filter(r => r !== 'finder' && r !== 'downloader') }),
    ...((ways === 'own' || ways === 'new') && { email: null, login: 'мира' }),
    ...(temp && { name: 'Гость 4821', email: null, roles: ['viewer'], accessUntil: new Date(Date.now() + 20 * 3_600_000).toISOString() }),
  } satisfies Partial<Me>)
  const own = ways === 'own' || ways === 'new'
  const methods: Partial<AuthMethods> = own ? { oidc: null, password: false, local: true, accounts: true, setup: ways === 'new' } : ways ? { demo: ways === 'demo' || ways === 'both', local: ways === 'local' || ways === 'both', password: false, ...((ways === 'demo' || ways === 'local') && { oidc: null }) } : { demo: false, local: false }
  const ago = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString()
  let blocks: Blocked[] = []
  const reports: Report[] = flags.get('reports') === 'none'
    ? []
    : [
        { id: 'c1', by: { id: 'u2', name: 'Лев' }, about: { id: 'u6', name: 'Оскар', avatarUrl: null, blocked: false }, reason: 'abuse', text: 'Да кто вообще выбирает такое кино, выключайте уже', note: 'Пишет так второй вечер подряд', at: ago(2), resolvedAt: null, resolvedBy: null },
        { id: 'c2', by: { id: 'u5', name: 'Вера' }, about: { id: 'u9', name: 'Савва', avatarUrl: null, blocked: true }, reason: 'spam', text: null, note: null, at: ago(70), resolvedAt: ago(60), resolvedBy: me.name },
      ]
  const sent = flags.get('problems') !== 'server'
  const problem = (id: string, by: string, text: string, hours: number, more: Partial<Problem> = {}): Problem => ({ id, by: { id: 'u5', name: by }, text, outgoing: text, screen: 'player', platform: 'web', app: '1.2.0', system: 'Safari, Mac', server: '1.2.0', trail: [], shot: false, at: ago(hours), sentAt: sent ? ago(hours) : null, waiting: false, resolvedAt: null, ...more })
  const problems = [
    problem('p1', 'Вера', 'Во весь экран не открывается окно с настройками комнаты: приходится выходить, менять и возвращаться.', 1),
    problem('p2', 'Лев', 'После паузы звук отстаёт на пару секунд', 5, { platform: 'ios', system: 'iOS 27.2', ...(sent && { sentAt: null, waiting: true }) }),
  ]
  /** Модуля нет — нет и его адресов */
  const gone = () => { throw new ApiFailure(404, 'not_found', 'Не найдено') }
  const closed = [/^\/(?:releases|downloads|missing|requests|me\/agents)(?:\/|$)/, /^\/admin\/(?:indexers|profiles|blocklist|history)(?:\/|$)/, /^\/titles\/[^/]+\/(?:releases|follow)(?:\/|$)/]
  const routes: Route[] = [
    ...(off ? ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].flatMap(method => closed.map((r): Route => [method, r, gone])) : []),
    ['POST', /^\/(?:auth\/setup|auth\/link\/.+|invites\/.+\/account)$/, (_, __, b) => { if (b.login === 'мира') throw new ApiFailure(400, 'bad_request', 'Это имя уже занято', 'login'); methods.setup = false; return { token: 'mock' } }],
    ['GET', /^\/auth\/link\/(.+)$/, ([, code]) => { if (code === 'old') throw new ApiFailure(404, 'not_found', 'Ссылка больше не действует: попросите новую'); return { serverName: 'Кинозал', name: 'Лев', login: code === 'first' ? null : 'лев' } }],
    ['PUT', /^\/me\/password$/, (_, __, b) => { if (b.current === 'нет') throw new ApiFailure(400, 'bad_request', 'Нынешний пароль не подошёл', 'current') }],
    ['POST', /^\/admin\/users\/[^/]+\/password-link$/, () => ({ url: `${location.origin}/password/Hk2vT9-example-pW4z`, expiresAt: new Date(Date.now() + 48 * 3_600_000).toISOString() })],
    ['POST', /^\/auth\/(?:demo|local)$/, (_, __, b) => { if (b.password === 'нет') throw new ApiFailure(401, 'wrong_login', 'Неверное имя или пароль'); return { token: 'mock' } }],
    ['DELETE', /^\/me$/, () => { if (!me.canDelete) throw new ApiFailure(409, 'last_admin', 'Вы единственный администратор: сначала назначьте другого') }],
    ['GET', /^\/blocks$/, () => blocks],
    ['PUT', /^\/blocks\/(.+)$/, (m) => { blocks = [...blocks.filter(b => b.id !== m[1]), { id: m[1]!, name: name(m[1]!), avatarUrl: null }]; part(m[1]!) }],
    ['DELETE', /^\/blocks\/(.+)$/, (m) => { blocks = blocks.filter(b => b.id !== m[1]) }],
    ['POST', /^\/reports$/, (_, __, b) => { reports.unshift({ id: `c${Date.now()}`, by: { id: me.id, name: me.name }, about: { id: b.userId, name: name(b.userId), avatarUrl: null, blocked: false }, reason: b.reason, text: b.text ?? null, note: b.note ?? null, at: ago(0), resolvedAt: null, resolvedBy: null }) }],
    ['POST', /^\/problems$/, (_, __, b) => { problems.unshift(problem(`p${Date.now()}`, me.name, b.text, 0, { screen: b.screen ?? null })) }],
    ['POST', /^\/errors$/, () => {}],
    ['GET', /^\/admin\/problems$/, (_, q) => ({ items: problems.filter(p => q.get('all') || !p.resolvedAt), repository: 'dalyhq/DalyCinema' })],
    ['POST', /^\/admin\/problems\/([^/]+)\/resolve$/, (m) => { problems.find(p => p.id === m[1])!.resolvedAt = ago(0) }],
    ['GET', /^\/admin\/reports$/, (_, q) => reports.filter(r => q.get('all') || !r.resolvedAt)],
    ['POST', /^\/admin\/reports\/([^/]+)\/resolve$/, (m) => { Object.assign(reports.find(r => r.id === m[1])!, { resolvedAt: ago(0), resolvedBy: me.name }) }],
  ]
  return { routes, methods }
}
