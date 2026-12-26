#!/usr/bin/env node
// Плагины под человека: свой вход в плагине-источнике прежнего договора, личный плагин из каталога, поиск от имени каждого
// и карточка человека у администратора. Без интернета: свой сайт, свой каталог и плагин-марионетка.
// Нужны psql, cargo и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
//   node tools/check-own-plugins.mjs [http://localhost:8500]
import { createHash, randomBytes } from 'node:crypto'
import http from 'node:http'
import { client, env, need, people, sql } from './lab.mjs'
import { puppet, stage } from './puppet.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const id = randomBytes(3).toString('hex')
const word = () => randomBytes(12).toString('hex')
const undo = []
const person = people(base, undo)
const users = { админ: word(), мира: word(), лев: word() }
const files = new Map()
const asked = []
let puppets
const server = http.createServer(async (q, r) => {
  const chunks = []
  for await (const c of q) chunks.push(c)
  const u = new URL(q.url, 'http://x')
  if (u.pathname === '/puppet') return puppets(q, r, Buffer.concat(chunks))
  const f = files.get(u.pathname)
  return f ? r.end(f) : r.writeHead(404).end()
}).listen(0, '127.0.0.1')
await new Promise(r => server.once('listening', r))
undo.push(async () => { server.close(); server.closeAllConnections() })
const site = server.address().port
const here = `http://127.0.0.1:${site}`

/** Источник прежнего договора: берёт вход из настроек и ничего не знает о людях. */
puppets = stage(async ({ call, arg }, host) => {
  const setting = async key => (await host({ op: 'setting', key })).ok
  const enter = async () => {
    const [auth, name, pass] = [await setting('auth'), await setting('username'), await setting('password')]
    await host({ op: 'log', level: 'info', text: `вхожу: ${name} ${pass}` })
    if (auth !== 'password' || users[name] !== pass) throw new Error(`сайт не пустил с паролем ${pass}`)
    return name
  }
  if (call === 'checkSettings') { await enter(); return null }
  if (call === 'search') {
    const name = await enter()
    asked.push([name, await setting('sort')])
    return [{ title: `Demo Pier 2024 1080p WEB-DL ${name}`, link: `magnet:?xt=urn:btih:${createHash('sha1').update(name).digest('hex')}`, sizeBytes: 5 << 20, seeders: 3 }]
  }
  if (call === 'shelves') return []
  throw Object.assign(new Error('не умею'), { code: 'unsupported' })
})
const about = (key, version = '1.0.0', more = {}) => ({
  key: `${key}-${id}`, name: `Марионетка ${key}`, version, description: 'Проверка', author: 'DalyCinema', provides: ['indexer'], hosts: [`127.0.0.1:${site}`],
  settings: [
    { key: 'auth', label: 'Вход', kind: 'choice', options: [{ value: 'password', label: 'Пароль' }, { value: 'cookie', label: 'Cookie' }], default: 'password' },
    { key: 'username', label: 'Имя', kind: 'text', required: true, when: { key: 'auth', is: 'password' } },
    { key: 'password', label: 'Пароль', kind: 'secret', required: true, when: { key: 'auth', is: 'password' } },
    { key: 'cookie', label: 'Cookie', kind: 'secret', required: true, when: { key: 'auth', is: 'cookie' } },
    { key: 'sort', label: 'Порядок', kind: 'choice', options: [{ value: 'new', label: 'Новые' }, { value: 'top', label: 'Лучшие' }], default: 'new' },
  ], ...more,
})

let failed = false
const api = await client(base)
const get = async path => (await api('GET', path)).json
const spoken = []
const who = (name, roles) => {
  const as = person(name, roles)
  return Object.assign(async (...a) => { const r = await as(...a); spoken.push(r.text); return r }, { id: as.id })
}
const cookie = await (async () => {
  const r = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/json' }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
  return r.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
})()
const refused = async (method, path, body) => api(method, path, body).then(() => null, e => e.message)

try {
  // ─── Общий источник прежнего договора ───
  const upload = async (wasm) => (await (await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { cookie, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/wasm' }, body: wasm })).json())
  const p = (await api('POST', '/api/admin/plugins', { token: (await upload(puppet(about('common'), site, 2))).token })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
  const flags = Object.fromEntries(p.settings.map(s => [s.key, !!s.personal]))
  need(p.personal && flags.auth && flags.username && flags.password && flags.cookie && !flags.sort, 'у источника прежнего договора вход стал личным, порядок — общим')
  await api('PATCH', `/api/admin/plugins/${p.id}`, { home: true, enabled: true, values: { username: 'админ', password: users.админ, sort: 'top' } })

  const [mira, lev, kid, watcher] = [who('Мира', 'downloader'), who('Лев', 'downloader'), who('Ника', 'viewer'), who('Глеб', 'viewer')]
  sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: kid.id })
  const q = `/api/releases?q=${encodeURIComponent('demo pier')}`
  const names = async (as) => { const r = (await as('GET', q)).json; return { names: r.items.map(i => i.title.split(' ').at(-1)), failed: r.failed } }
  const mine = async (as, plugin = p.id) => (await as('GET', '/api/me/plugins')).json.find(x => x.id === plugin)
  let m = await mine(mira)
  need(m && !m.own && m.account.state === 'none' && m.shared && m.settings.length === 4 && !('sort' in m.values), 'у человека в настройках — только его поля, общий аккаунт открыт')
  need((await names(mira)).names.join() === 'админ', 'своего входа нет — ищет под общим')

  // ─── Свой вход ───
  const own = `/api/me/plugins/${p.id}`
  let r = await mira('PATCH', own, { values: { username: 'мира', password: 'не тот' } })
  need(r.status === 400 && !r.text.includes('не тот') && (await mine(mira)).account.state === 'none', 'неверный пароль не сохранён и в ответе скрыт')
  r = await mira('PATCH', own, { values: { username: 'мира' } })
  need(r.status === 400 && r.json.error.field === 'password', 'имя без пароля: чужой пароль не подставится, ошибка у поля')
  r = await mira('PATCH', own, { values: { username: 'мира', password: users.мира } })
  need(r.status === 200 && r.json.account.state === 'connected' && r.json.hasSecrets.includes('password') && r.json.values.username === 'мира', 'свои данные приняты')
  asked.length = 0
  need((await names(mira)).names.join() === 'мира' && asked.at(-1)[1] === 'top', 'поиск идёт под своим именем, общие настройки — администратора')
  need((await names(lev)).names.join() === 'админ', 'найденное под чужим аккаунтом другому не показано')
  need((await names(mira)).names.join() === 'мира', 'и обратно тоже')
  await api('PATCH', `/api/admin/plugins/${p.id}`, { sharedAccount: false })
  const alone = await names(lev)
  need(!alone.names.length && alone.failed[0]?.code === 'plugin_account', 'общий аккаунт закрыт — сайт зовёт подключить свой')
  need((await get('/api/admin/indexers')).find(i => i.pluginId === p.id)?.lastError == null, 'источнику чужие аккаунты в вину не идут')
  users.мира = word()
  need((await names(mira)).failed.length === 1 && (await names(mira)).failed[0].error.includes('не пустил'), 'пароль на сайте сменили — человек видит причину')
  need((await mine(mira)).account.error && !(await get('/api/admin/plugins')).find(x => x.id === p.id).lastError, 'ошибка — у него, а не у всего плагина')
  await mira('PATCH', own, { values: { password: users.мира } })
  need((await names(mira)).names.join() === 'мира', 'новый пароль — снова работает')

  // ─── Личный плагин ───
  const wasm = { 'one.wasm': puppet(about('mine'), site, 2), 'info.wasm': puppet(about('info', '1.0.0', { provides: ['metadata'] }), site, 2), 'two.wasm': puppet(about('mine', '1.1.0'), site, 2) }
  const entry = (version, url) => ({ version, url, sha256: createHash('sha256').update(wasm[url]).digest('hex') })
  for (const [k, v] of Object.entries(wasm)) files.set(`/${k}`, v)
  const card = (key, provides, versions) => ({ key: `${key}-${id}`, name: `Марионетка ${key}`, description: 'Проверка', author: 'DalyCinema', provides, hosts: [`127.0.0.1:${site}`], versions })
  const list = (...mineVersions) => files.set('/catalog.json', JSON.stringify({ name: `Каталог ${id}`, plugins: [card('mine', ['indexer'], mineVersions), card('info', ['metadata'], [entry('1.0.0', 'info.wasm')])] }))
  list(entry('1.0.0', 'one.wasm'))
  const catalog = (await api('POST', '/api/admin/plugins/catalogs', { url: `${here}/catalog.json` })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/catalogs/${catalog.id}`))
  const shelf = async as => (await as('GET', '/api/me/plugins/catalog')).json
  const offered = await shelf(mira)
  need(offered.allowed && offered.plugins.some(x => x.key === `mine-${id}` && !x.installed && !x.common) && !offered.plugins.some(x => x.key === `info-${id}`), 'в каталоге — то, что годится одному человеку')
  need((await shelf(kid)).allowed === false && (await kid('POST', '/api/me/plugins/inspect', { key: `mine-${id}` })).status === 403, 'ребёнку каталог закрыт')
  need((await shelf(watcher)).allowed === true, 'обычному зрителю открыт')
  await api('PATCH', `/api/admin/users/${watcher.id}`, { limits: { ownPlugins: false } })
  need((await watcher('GET', '/api/me')).json.ownPlugins === false && (await shelf(watcher)).allowed === false, 'администратор может закрыть и его')
  need((await mira('POST', '/api/me/plugins/inspect', { key: `info-${id}` })).status === 400 && (await mira('POST', '/api/admin/plugins/inspect', { url: `${here}/one.wasm` })).status === 403, 'поставить можно только из каталога: ни файла, ни адреса')
  const offer = (await mira('POST', '/api/me/plugins/inspect', { key: `mine-${id}` })).json
  need((await lev('POST', '/api/me/plugins', { token: offer.token })).status === 400, 'чужое предложение не подходит')
  const again = (await mira('POST', '/api/me/plugins/inspect', { key: `mine-${id}` })).json
  m = (await mira('POST', '/api/me/plugins', { token: again.token })).json
  need(m.own && m.enabled && m.settings.length === 5, 'поставлен себе, включён, все настройки — свои')
  need(!(await mine(lev, m.id)) && (await lev('PATCH', `/api/me/plugins/${m.id}`, { enabled: false })).status === 404 && (await lev('DELETE', `/api/me/plugins/${m.id}`)).status === 404, 'другому его не видно и не тронуть')
  need(!(await get('/api/admin/plugins')).some(x => x.id === m.id) && (await refused('PATCH', `/api/admin/plugins/${m.id}`, { enabled: false }))?.includes('404') && !(await get('/api/admin/indexers')).some(i => i.pluginId === m.id), 'среди общих плагинов и источников его нет')
  sql(`UPDATE plugins SET home = true WHERE id = :'id';`, { id: m.id })
  r = await mira('PATCH', `/api/me/plugins/${m.id}`, { values: { username: 'лев', password: users.лев, sort: 'top' } })
  need(r.status === 200, 'данные личного плагина')
  need((await names(mira)).names.sort().join() === 'лев,мира', 'у хозяйки ищут оба: общий под её именем и личный')
  need(!(await names(lev)).names.length, 'у другого личный не ищет')
  need((await shelf(mira)).plugins.find(x => x.key === `mine-${id}`).installed === '1.0.0' && !(await shelf(lev)).plugins.find(x => x.key === `mine-${id}`).installed, 'каталог помнит, у кого что стоит')
  await mira('PATCH', `/api/me/plugins/${m.id}`, { enabled: false })
  need((await names(mira)).names.join() === 'мира' && (await mine(mira, m.id)).enabled === false, 'выключен — молчит, но из настроек не пропал')
  await mira('PATCH', `/api/me/plugins/${m.id}`, { enabled: true })
  list(entry('1.0.0', 'one.wasm'), entry('1.1.0', 'two.wasm'))
  sql(`UPDATE plugin_catalogs SET fetched_at = now() - interval '2 hours' WHERE id = :'id';`, { id: catalog.id })
  await shelf(mira)
  need((await mine(mira, m.id)).update === '1.1.0' && (await mine(mira)).update === undefined, 'о новой версии личного плагина сказано хозяйке')
  const fresh = (await mira('POST', '/api/me/plugins/inspect', { key: `mine-${id}` })).json
  r = await mira('POST', '/api/me/plugins', { token: fresh.token })
  need(fresh.replaces === '1.0.0' && r.json.id === m.id && r.json.version === '1.1.0' && !r.json.update && r.json.values.username === 'лев', 'обновление: данные на месте')

  // Общий такой же уступает личному
  const twin = (await api('POST', '/api/admin/plugins', { token: (await upload(wasm['one.wasm'])).token })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${twin.id}`))
  await api('PATCH', `/api/admin/plugins/${twin.id}`, { home: true, enabled: true, values: { username: 'админ', password: users.админ } })
  need((await names(mira)).names.sort().join() === 'лев,мира' && (await names(lev)).names.join() === 'админ', 'такой же общий у хозяйки уступает личному, у остальных работает')

  // ─── Карточка человека ───
  const file = async as => api('GET', `/api/admin/users/${as.id}/plugins`)
  const seen = await file(mira)
  spoken.push(seen.text)
  const rows = seen.json.plugins
  need(rows.length === 2 && rows.find(x => x.id === m.id).own && rows.every(x => x.state === 'connected') && Array.isArray(seen.json.computers), 'администратор видит плагины человека и состояние входа')
  need(!/"(values|login|hasSecrets)"/.test(seen.text) && !seen.text.includes('"лев"'), 'а что человек ввёл — нет')
  await api('PATCH', `/api/admin/users/${mira.id}/plugins/${m.id}`, { enabled: false })
  need((await mine(mira, m.id)).enabled === false && (await names(mira)).names.sort().join() === 'админ,мира', 'администратор выключил личный плагин')
  await api('DELETE', `/api/admin/users/${mira.id}/plugins/${p.id}`)
  need((await mine(mira)).account.state === 'none', 'и отключил её аккаунт в общем')
  need((await refused('PATCH', `/api/admin/users/${lev.id}/plugins/${m.id}`, { enabled: true }))?.includes('404'), 'через чужую карточку плагин не тронуть')
  await api('DELETE', `/api/admin/users/${mira.id}/plugins/${m.id}`)
  need(!(await mine(mira, m.id)) && (await file(mira)).json.plugins.length === 0, 'личный плагин удалён')
  const log = (await api('GET', '/api/admin/audit?limit=20')).text
  spoken.push(log)
  need(log.includes('Марионетка mine · Мира'), 'в журнале администратора это записано')

  // ─── Уборка ───
  const last = (await lev('POST', '/api/me/plugins/inspect', { key: `mine-${id}` })).json
  const gone = (await lev('POST', '/api/me/plugins', { token: last.token })).json
  sql(`DELETE FROM users WHERE id = :'id';`, { id: lev.id })
  need(sql(`SELECT count(*) FROM plugins WHERE id = :'id';`, { id: gone.id }) === '0', 'удалили человека — ушли и его плагины')
  spoken.push((await api('GET', `/api/admin/plugins/${p.id}/log`)).text, (await api('GET', '/api/admin/plugins')).text)
  need(!Object.values(users).some(x => spoken.some(t => t.includes(x))), 'ни один пароль не вышел ни в ответах, ни в журналах')
} catch (e) { failed = true; console.error('✗', e.stack) }
for (const f of undo) await f().catch(e => console.error(e.message))
console.log(failed ? 'проверка не прошла' : 'всё в порядке')
process.exit(failed ? 1 : 0)
