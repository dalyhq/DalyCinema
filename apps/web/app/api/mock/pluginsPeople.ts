// Плагины, третья часть мока: свои аккаунты людей, рассказ о просмотре, раздел у фильма, пробы. Дополняет pluginsMore.ts
import type { MyCatalog, MyPlugin, PersonPlugins, Plugin, PluginAccount, PluginAbility, PluginSection, PluginSignIn, PluginTrial, TitleCard } from '../types'
import { ApiFailure } from '../client'
import { plugins } from './plugins'
import { SIGN } from './signs'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Body = any
const flags = new URLSearchParams(location.search)
const old = flags.get('admin') === 'old'
const pause = (ms: number) => new Promise(r => setTimeout(r, ms))
const at = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const DAY = 1440
const none = (): PluginAccount => ({ way: null, login: null, userAgent: null, state: 'none', error: null, endsAt: null, lastOkAt: null })
const ways: PluginSignIn = { for: 'any', ways: [
  { kind: 'password' },
  { kind: 'cookie', hosts: ['films.example.org'] },
  { kind: 'token', label: 'Ключ из профиля', note: 'Профиль на сайте, раздел «Для программ».' },
  { kind: 'oauth', label: 'Фильмотека' },
] }
if (plugins.length && !old) {
  plugins.push(
    { key: 'filmoteka', name: 'Фильмотека', version: '2.0.0', sha256: 'c2'.repeat(32), id: 'pl3', icon: SIGN.archive, description: 'Закрытый каталог редкого кино. У каждого может быть свой аккаунт.', author: 'Архив «Плёнка»', homepage: 'https://films.example.org', provides: ['indexer', 'section'], hosts: ['films.example.org', '*.films.example.org'], settings: [], values: {}, hasSecrets: [], enabled: true, home: false, viaAgent: false, lastOkAt: at(3), signIn: ways, personal: true, sharedAccount: true, account: { ...none(), way: 'cookie', userAgent: 'Mozilla/5.0', state: 'connected', endsAt: at(-2 * DAY), lastOkAt: at(3) }, oauth: { redirect: `${location.origin}/api/plugins/oauth/callback`, own: false, clientId: flags.has('app') ? 'dalycinema' : null }, people: [{ userId: 'u2', name: 'Лев', state: 'login', watching: false }, { userId: 'u3', name: 'Мира', state: 'connected', watching: true }], versions: [], access: [], categories: [], stats: { calls: 240, failures: 4, avgMs: 610, lastMs: 480 } },
    { key: 'marks', name: 'Дневник просмотров', version: '1.0.0', sha256: 'd3'.repeat(32), id: 'pl4', icon: SIGN.diary, description: 'Отмечает просмотренное на сайте дневника.', author: 'Ника', homepage: null, provides: ['watching', 'pages'], hosts: ['diary.example.org'], settings: [], values: {}, hasSecrets: [], enabled: true, home: false, viaAgent: false, lastOkAt: at(90), signIn: { for: 'own', ways: [{ kind: 'oauth', label: 'Дневник' }] }, personal: true, sharedAccount: true, account: none(), oauth: { redirect: `${location.origin}/api/plugins/oauth/callback`, own: true, clientId: 'dalycinema' }, people: [], versions: [], access: [], categories: [], stats: { calls: 31, failures: 0, avgMs: 120, lastMs: 98 } },
  )
  const row = (ability: PluginAbility, calls: number, min: number, lastMs: number, error?: string) => ({ ability, calls, failures: error ? 4 : 0, lastAt: at(min), lastMs, error: error ?? null })
  const did: Record<string, Plugin['abilities']> = {
    filmoteka: [row('indexer', 212, 3, 480), row('section', 28, 14, 5020, 'films.example.org не ответил за 5 секунд')],
    marks: [row('watching', 27, 90, 98)],
    kinoteka: [row('metadata', 480, 3, 190), row('actions', 32, 210, 44)],
  }
  for (const p of plugins) p.abilities = did[p.key] ?? []
}
const mine: MyPlugin[] = old || flags.get('plugins') === 'none' || flags.get('empty') ? [] : plugins.filter(p => p.personal).map((p, i) => ({
  own: false, enabled: true, version: p.version, viaAgent: false, commonAgent: false, id: p.id, key: p.key, name: p.name, icon: p.icon, description: p.description, site: p.hosts[0], hosts: p.hosts, provides: p.provides, settings: i ? [] : [{ key: 'team', label: 'Любимая студия', kind: 'text', note: 'Её раздачи окажутся выше.' }], values: {}, hasSecrets: [],
  signIn: p.signIn, noOauth: p.oauth ? !p.oauth.clientId : false, account: none(), shared: p.key === 'filmoteka', watching: p.provides.includes('watching') ? false : null, needsAccount: p.key === 'marks', ownAgent: false, hasAgent: true,
}))
// Источник прежнего договора: своего окна входа у него нет, только поля. И личный плагин — его ставят из каталога
const auth = { key: 'auth', label: 'Вход', kind: 'choice' as const, options: [{ value: 'password', label: 'По имени и паролю' }, { value: 'cookie', label: 'По cookie' }], default: 'password', personal: true }
const fields = [auth,
  { key: 'username', label: 'Имя на сайте', kind: 'text' as const, required: true, when: { key: 'auth', is: 'password' }, personal: true },
  { key: 'password', label: 'Пароль', kind: 'secret' as const, required: true, when: { key: 'auth', is: 'password' }, personal: true },
  { key: 'cookie', label: 'Cookie', kind: 'secret' as const, required: true, when: { key: 'auth', is: 'cookie' }, personal: true },
  { key: 'user_agent', label: 'User-Agent', kind: 'text' as const, when: { key: 'auth', is: 'cookie' }, personal: true },
]
const basic = { values: {}, hasSecrets: [], signIn: null, account: none(), shared: false, watching: null, needsAccount: true, ownAgent: false, hasAgent: false, enabled: true, viaAgent: false, commonAgent: false }
const shop: MyCatalog['plugins'] = [
  { key: 'club', name: 'Киноклуб «Причал»', version: '1.2.0', description: 'Ищет по каталогу клуба под вашим именем.', author: 'Ника', url: '', sha256: '', catalog: 'DalyCinema', installed: flags.has('own') ? '1.1.0' : null, provides: ['indexer'], hosts: ['club.example.org'], categories: ['indexer'], common: false },
  { key: 'evening', icon: SIGN.weekend, name: 'Полка на вечер', version: '1.0.0', description: 'Каждый день — одно короткое кино.', author: 'Архив «Плёнка»', url: '', sha256: '', catalog: 'DalyCinema', installed: null, provides: ['shelves'], hosts: ['evening.example.org'], categories: ['shelves'], common: false },
  { key: 'filmoteka', icon: SIGN.archive, name: 'Фильмотека', version: '2.0.0', description: 'Закрытый каталог редкого кино.', author: 'Архив «Плёнка»', url: '', sha256: '', catalog: 'DalyCinema', installed: null, provides: ['indexer', 'section'], hosts: ['films.example.org'], categories: ['indexer'], common: true },
]
const personal = (key: string): MyPlugin => { const p = shop.find(x => x.key === key)!; return { ...basic, own: true, id: `own${key}`, key, name: p.name, icon: p.icon, description: p.description, version: p.version, site: p.hosts![0], hosts: p.hosts!, provides: p.provides!, settings: key === 'club' ? fields : [], needsAccount: key === 'club', commonAgent: key === 'club' } }
if (mine.length) {
  mine.push({ ...basic, own: false, id: 'old1', key: 'pier', name: 'Архив «Маяк»', version: '1.4.0', icon: SIGN.archive, description: 'Поиск по архиву.', site: 'pier.example.org', hosts: ['pier.example.org'], provides: ['indexer'], settings: fields, shared: true })
  if (flags.has('own')) mine.push({ ...personal('club'), version: '1.1.0', update: '1.2.0', values: { username: 'мира' }, hasSecrets: ['password'], account: { ...none(), state: 'connected', lastOkAt: at(12) } })
}
const people = (id: string): PersonPlugins => (id === 'u4' ? { plugins: [], computers: [] } : {
  plugins: [
    { id: 'ownclub', key: 'club', name: 'Киноклуб «Причал»', version: '1.1.0', provides: ['indexer'], hosts: ['club.example.org'], own: true, enabled: true, personal: true, watching: false, ownAgent: true, state: 'connected', lastOkAt: at(12), calls: 214, failures: 3 },
    { id: 'ownevening', key: 'evening', name: 'Полка на вечер', version: '1.0.0', provides: ['shelves'], hosts: ['evening.example.org'], own: true, enabled: false, personal: false, watching: false, ownAgent: false, state: 'none', calls: 6, failures: 0 },
    { id: 'pl3', key: 'filmoteka', name: 'Фильмотека', icon: SIGN.archive, version: '2.0.0', provides: ['indexer'], hosts: ['films.example.org'], own: false, enabled: true, personal: true, watching: false, ownAgent: false, state: 'login', lastError: 'Сайт просит войти заново: пароль сменили' },
    { id: 'pl4', key: 'marks', name: 'Дневник просмотров', icon: SIGN.diary, version: '1.0.0', provides: ['watching'], hosts: ['diary.example.org'], own: false, enabled: true, personal: true, watching: true, ownAgent: false, state: 'connected', lastOkAt: at(90) },
  ],
  computers: [{ id: 'c1', name: 'Ноутбук', version: '0.1.0', os: 'macos', main: true, online: true, createdAt: at(9000), lastSeenAt: at(0), since: at(90), tookMs: 14 }],
})
if (flags.has('mine') && mine[0]) {
  Object.assign(mine[0], { account: { ...none(), way: 'password', login: 'saito', state: flags.get('mine') === 'login' ? 'login' : 'connected', error: flags.get('mine') === 'login' ? 'Сайт просит войти заново: пароль сменили' : null, lastOkAt: at(30) } })
}

/** Общее для своего и общего аккаунта: окно одно */
async function enter(b: Body): Promise<PluginAccount> {
  await pause(700)
  if (b.way === 'password' && b.password.length < 4) throw new ApiFailure(400, 'password', 'Сайт не принял пароль', 'password')
  if (b.way === 'password' && b.login === 'code' && b.code !== '123456') throw new ApiFailure(409, 'plugin_code', 'Код из приложения сайта')
  if (b.way === 'cookie' && !b.userAgent) throw new ApiFailure(409, 'plugin_cookie_refused', 'Сайт не пускает с этими cookie. Часто они привязаны к адресу, откуда вы входили, а запросы отправляет сервер: пустите их через агента на своём компьютере. Или проверьте User-Agent')
  return { ...none(), way: b.way, login: b.way === 'password' ? b.login : null, userAgent: b.userAgent || null, state: 'connected', endsAt: b.endsAt ?? null, lastOkAt: at(0) }
}
const oauth = async () => { await pause(300); return { state: 'начато', url: `${location.origin}${location.pathname}?mock=1&oauth=начато.билет` } }
const find = (id: string) => mine.find(p => p.id === id)!
const card = (id: string) => plugins.find(p => p.id === id)!
const blocks = (cards: TitleCard[]): PluginSection[] => [{ pluginId: 'pl3', plugin: 'Фильмотека', icon: SIGN.archive, title: 'Фильмотека', blocks: [
  { kind: 'stats', items: [{ label: 'Зрители', value: '8,1', note: '412 оценок' }, { label: 'Критики', value: '7,4' }, { label: 'Копий', value: '3' }] },
  { kind: 'list', items: [{ title: 'Рецензия «Море молчит»', note: 'Архив «Плёнка», 2021', link: 'https://films.example.org/r/1' }, { title: 'Все копии', note: 'Плёнка 35 мм, реставрация 4K', path: 'copies' }] },
  { kind: 'cards', title: 'Той же студии', items: cards.slice(4, 8) },
] }]

export const peoplePluginRoutes = (cards: TitleCard[]): [string, RegExp, (m: string[], q: URLSearchParams, b: Body) => unknown][] => (old ? [] : [
  ['GET', /^\/me\/plugins$/, () => [...mine]],
  ['PATCH', /^\/me\/plugins\/(\w+)$/, async (m, _, b) => { await pause(200); const { values, ...rest } = b; const p = find(m[1]!); const secret = p.settings.filter(s => s.kind === 'secret' && values?.[s.key]).map(s => s.key); if (values?.password && values.password.length < 4) throw new ApiFailure(400, 'invalid', 'Сайт не принял пароль', 'password'); const open = Object.fromEntries(Object.entries(values ?? {}).filter(([k]) => !secret.includes(k))); Object.assign(p, rest, values && { values: { ...p.values, ...open }, hasSecrets: [...new Set([...p.hasSecrets, ...secret])], account: p.signIn ? p.account : { ...none(), state: 'connected', lastOkAt: at(0) } }); return { ...p } }],
  ['GET', /^\/me\/plugins\/catalog$/, async (): Promise<MyCatalog> => { await pause(400); return { allowed: true, plugins: shop } }],
  ['POST', /^\/me\/plugins\/inspect$/, async (_, __, b) => { await pause(500); const p = shop.find(x => x.key === b.key)!; return { ...p, token: p.key, settings: [], replaces: p.installed, newHosts: [], access: [], newAccess: [] } }],
  ['POST', /^\/me\/plugins$/, async (_, __, b) => { await pause(500); const p = shop.find(x => x.key === b.token)!; p.installed = p.version; const was = mine.find(x => x.id === `own${p.key}`); if (was) return Object.assign(was, { version: p.version, update: null }); mine.push(personal(p.key)); return mine.at(-1) }],
  ['DELETE', /^\/me\/plugins\/(\w+)$/, (m) => { const p = find(m[1]!); mine.splice(mine.indexOf(p), 1); const x = shop.find(s => s.key === p.key); if (x) x.installed = null }],
  ['GET', /^\/admin\/users\/(\w+)\/plugins$/, m => people(m[1]!)],
  ['PATCH', /^\/admin\/users\/(\w+)\/plugins\/(\w+)$/, () => undefined],
  ['DELETE', /^\/admin\/users\/(\w+)\/(plugins|agents)\/(\w+)$/, () => undefined],
  ['PUT', /^\/me\/plugins\/(\w+)\/account$/, async (m, _, b) => Object.assign(find(m[1]!), { account: await enter(b) })],
  ['DELETE', /^\/me\/plugins\/(\w+)\/account$/, m => Object.assign(find(m[1]!), { account: none(), values: {}, hasSecrets: [], watching: find(m[1]!).watching == null ? null : false })],
  ['POST', /^\/me\/plugins\/(\w+)\/test$/, async () => { await pause(500); return { ok: true } }],
  ['POST', /^\/me\/plugins\/(\w+)\/oauth$/, oauth],
  ['POST', /^\/me\/plugins\/(\w+)\/oauth\/finish$/, (m) => { find(m[1]!).account = { ...none(), way: 'oauth', state: 'connected' }; return { done: true } }],
  ['PUT', /^\/admin\/plugins\/(\w+)\/account$/, async (m, _, b) => Object.assign(card(m[1]!), { account: await enter(b) })],
  ['DELETE', /^\/admin\/plugins\/(\w+)\/account$/, m => Object.assign(card(m[1]!), { account: none() })],
  ['POST', /^\/admin\/plugins\/(\w+)\/oauth$/, oauth],
  ['POST', /^\/admin\/plugins\/(\w+)\/oauth\/finish$/, (m) => { card(m[1]!).account = { ...none(), way: 'oauth', state: 'connected' }; return { done: true } }],
  ['PATCH', /^\/admin\/plugins\/(pl[34])$/, async (m, _, b) => { await pause(200); const { oauthApp, ...rest } = b; const p = card(m[1]!); if (oauthApp) { p.oauth!.clientId = oauthApp.id || null; const own = mine.find(x => x.id === p.id); if (own) own.noOauth = !oauthApp.id } return Object.assign(p, rest) }],
  ['POST', /^\/admin\/plugins\/(\w+)\/try$/, async (_, __, b): Promise<PluginTrial> => {
    await pause(600)
    if (b.ability === 'section') return { ok: false, error: 'films.example.org не ответил за 5 секунд', tookMs: 5012, sent: JSON.stringify({ title: 'Тихая гавань', year: 2019 }, null, 2) }
    if (b.ability === 'watching') return { ok: true, dry: true, tookMs: 1, sent: JSON.stringify({ kind: 'finished', title: { title: 'Ночной город', season: 3, episode: 2, tmdb: 910001 } }, null, 2) }
    return { ok: true, tookMs: 480, count: 2, sent: JSON.stringify({ words: ['film'] }, null, 2), got: JSON.stringify([{ title: 'Ночной поезд (1958) 720p', seeders: 12 }, { title: 'Тихая гавань (2019) 1080p', seeders: 3 }], null, 2) }
  }],
  ['GET', /^\/plugins\/sections$/, async () => { await pause(400); return blocks(cards) }],
])
