#!/usr/bin/env node
// Уведомления на устройства: поддельная служба браузера расшифровывает письма ключами подписки и сверяет подпись сервера,
// поддельная служба Apple — подпись ключом .p8. Свой сервер и базу dalycinema_check_push поднимает сама; нужен psql.
//   node tools/check-push.mjs <адрес> <сервер>
import { execFileSync, spawn } from 'node:child_process'
import { createDecipheriv, createECDH, createHash, createPublicKey, generateKeyPairSync, hkdfSync, randomBytes, verify } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import http from 'node:http'
import http2 from 'node:http2'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { env, need, sleep, until } from './lab.mjs'

const [near = 'http://localhost:8611', bin = 'target/debug/dalycinema'] = process.argv.slice(2)
const port = Number(new URL(near).port) + 1
const base = `http://localhost:${port}`
const DB = 'dalycinema_check_push'
const main = new URL(env.DALYCINEMA_DATABASE_URL)
const own = Object.assign(new URL(main), { pathname: `/${DB}` })
const psql = (q, db) => execFileSync('psql', ['-XqAt', '-v', 'ON_ERROR_STOP=1', '-c', q], { stdio: 'pipe', env: { ...process.env, PGHOST: main.hostname, PGPORT: main.port || '5432', PGUSER: main.username, PGPASSWORD: decodeURIComponent(main.password), PGDATABASE: db } }).toString().trim()
const sql = q => psql(q, DB)
const data = mkdtempSync(join(tmpdir(), 'dalycinema-push-'))
const b64 = b => Buffer.from(b).toString('base64url')
const open = s => JSON.parse(Buffer.from(s, 'base64url'))

// ─── Браузер и его служба ───
/** Подписка, как её делает браузер: ключи остаются у него */
function browser(name) {
  const keys = createECDH('prime256v1')
  keys.generateKeys()
  const auth = randomBytes(16)
  return { name, keys, auth, got: [], answers: [], sub: { endpoint: `${service}/p/${name}`, keys: { p256dh: b64(keys.getPublicKey()), auth: b64(auth) } } }
}
const hkdf = (secret, salt, info, n) => Buffer.from(hkdfSync('sha256', secret, salt, info, n))
/** RFC 8291 с другой стороны: теми же шагами, но своим кодом */
function decrypt(b, body) {
  const salt = body.subarray(0, 16), size = body.readUInt32BE(16), theirs = body.subarray(21, 21 + body[20])
  if (size !== 4096 || theirs.length !== 65) throw new Error('неверный заголовок записи')
  const secret = hkdf(b.keys.computeSecret(theirs), b.auth, Buffer.concat([Buffer.from('WebPush: info\0'), b.keys.getPublicKey(), theirs]), 32)
  const d = createDecipheriv('aes-128-gcm', hkdf(secret, salt, 'Content-Encoding: aes128gcm\0', 16), hkdf(secret, salt, 'Content-Encoding: nonce\0', 12))
  const data = body.subarray(21 + 65)
  d.setAuthTag(data.subarray(-16))
  const text = Buffer.concat([d.update(data.subarray(0, -16)), d.final()])
  if (text.at(-1) !== 2) throw new Error('нет признака последней записи')
  return JSON.parse(text.subarray(0, -1))
}
const point = raw => createPublicKey({ format: 'jwk', key: { kty: 'EC', crv: 'P-256', x: b64(raw.subarray(1, 33)), y: b64(raw.subarray(33)) } })
const signed = (jwt, key) => { const [h, c, s] = jwt.split('.'); return verify('sha256', Buffer.from(`${h}.${c}`), { key, dsaEncoding: 'ieee-p1363' }, Buffer.from(s, 'base64url')) }
const all = new Map()
const make = (name) => { const b = browser(name); all.set(b.sub.endpoint, b); return b }
const web = http.createServer(async (q, r) => {
  const b = all.get(service + q.url)
  const chunks = []
  for await (const c of q) chunks.push(c)
  const answer = b.answers.shift() ?? 201
  if (answer === 'silence') return
  b.got.push({ status: answer, at: Date.now(), headers: q.headers, body: Buffer.concat(chunks), said: decrypt(b, Buffer.concat(chunks)) })
  r.writeHead(answer, answer === 429 ? { 'retry-after': '3' } : {}).end()
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))
const service = `http://127.0.0.1:${web.address().port}`

// ─── Служба Apple ───
const p8 = generateKeyPairSync('ec', { namedCurve: 'P-256' })
const apple = { got: [], answer: () => [200] }
const apns = http2.createServer(async (q, r) => {
  const chunks = []
  for await (const c of q) chunks.push(c)
  const token = q.url.split('/').at(-1), sandbox = q.headers[':authority'].endsWith(String(apnsPort[1]))
  const [status, reason] = apple.answer(token, sandbox)
  apple.got.push({ status, token, sandbox, headers: q.headers, body: JSON.parse(Buffer.concat(chunks)) })
  r.writeHead(status).end(reason ? JSON.stringify({ reason }) : '')
})
const apns2 = http2.createServer((q, r) => apns.emit('request', q, r))
const apnsPort = []
for (const s of [apns, apns2]) { s.listen(0, '127.0.0.1'); await new Promise(r => s.once('listening', r)); apnsPort.push(s.address().port) }

// ─── Сервер ───
let server
const secret = randomBytes(32).toString('hex')
async function start(more = {}) {
  server = spawn(bin, { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, ...env, DALYCINEMA_DATABASE_URL: own.href, DALYCINEMA_SECRET_KEY: secret, DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: `127.0.0.1:${port}`, DALYCINEMA_DATA_DIR: data,
    DALYCINEMA_PUSH_HOME: 'true', DALYCINEMA_PUSH_RETRY: '1', DALYCINEMA_APNS_URL: `http://127.0.0.1:${apnsPort[0]}`, DALYCINEMA_APNS_SANDBOX_URL: `http://127.0.0.1:${apnsPort[1]}`, ...more } })
  server.stdout.on('data', (d) => { log += d })
  await until(() => fetch(`${base}/api/health`).then(r => r.ok, () => false), 30_000, 'сервер поднялся')
}
let log = ''
async function stop() { const done = new Promise(r => server.once('exit', r)); server.kill('SIGTERM'); await done }

/** Вход на ещё одном устройстве */
function login(user, name = 'Chrome, Mac', platform = 'web') {
  const token = randomBytes(32).toString('base64url')
  const id = sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode('${createHash('sha256').update(token).digest('hex')}', 'hex'), '${user}', '${name}', '${platform}', now() + interval '1 hour') RETURNING id`)
  const as = async (method, path, body, lang = 'ru') => {
    const r = await fetch(base + path, { method, headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json', 'accept-language': lang }, body: body && JSON.stringify(body) })
    const text = await r.text()
    return { status: r.status, text, json: text.startsWith('{') || text.startsWith('[') ? JSON.parse(text) : null }
  }
  return Object.assign(as, { id, user })
}
const person = (name, roles, more = '') => sql(`INSERT INTO users (name, roles${more && ', max_age'}) VALUES ('${name}', '{${roles}}'${more}) RETURNING id`)
/** Уведомление напрямую; удаление несуществующего входа будит очередь, как будит её настоящее событие */
const notice = async (user, kind, title = null, data = {}) => {
  const id = sql(`INSERT INTO notifications (user_id, kind, title_id, data) VALUES ('${user}', '${kind}', ${title ? `'${title}'` : 'NULL'}, '${JSON.stringify(data)}') RETURNING id`)
  await wake()
  return id
}
const wake = () => root('DELETE', '/api/me/devices/019b0000-0000-7000-8000-000000000000')
const join_ = (as, b, lang) => as('PUT', '/api/me/push', { web: b.sub }, lang)
const came = (b, n = 1, what = `письмо для ${b.name}`) => until(() => b.got.length >= n && b.got[n - 1], 8000, what)
const quiet = async (b, n, what) => { await sleep(1300); need(b.got.length === n, what) }
const left = () => sql('SELECT count(*) FROM push_queue')
const devices = async as => (await as('GET', '/api/me/push')).json.devices

let root, failed = false
try {
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`, 'postgres')
  psql(`CREATE DATABASE ${DB}`, 'postgres')
  await start()
  root = login(person('Вера', 'admin'))
  const mira = login(person('Мира', 'viewer')), lev = login(person('Лев', 'viewer'))
  const kid = login(person('Тёма', 'viewer', ', 12'))
  const film = (name, age) => sql(`INSERT INTO titles (kind, title, age_rating) VALUES ('movie', '${name}', '${age}+') RETURNING id`)
  const lantern = film('Фонарщик с Верхней улицы', 6), dark = film('Тёмная вода', 18)

  // ─── Письмо ───
  const state = (await mira('GET', '/api/me/push')).json
  const key = Buffer.from(state.key, 'base64url')
  need(key.length === 65 && key[0] === 4 && !state.apple && !state.devices.length, 'сервер отдаёт свой открытый ключ, устройств пока нет')
  const mac = make('mac')
  need((await join_(mira, mac)).status === 204 && (await devices(mira))[0].current, 'браузер подписан')
  await lev('PUT', `/api/friends/${mira.user}`)
  const first = await came(mac)
  const bell = (await mira('GET', '/api/notifications')).json.items[0]
  need(first.said.title === bell.title && first.said.text === bell.text && first.said.href === bell.href && first.said.id === bell.id && bell.title === 'Лев', 'письмо расшифровано ключами подписки: в нём то же, что в колокольчике')
  need(!first.body.includes(Buffer.from('Лев')) && first.headers['content-encoding'] === 'aes128gcm' && first.headers.ttl === '86400' && /^[\w-]{32}$/.test(first.headers.topic), 'по дороге текст закрыт, заголовки — по стандарту')
  const [, jwt, k] = first.headers.authorization.match(/^vapid t=([^,]+), k=(.+)$/)
  const claims = open(jwt.split('.')[1])
  need(k === state.key && signed(jwt, point(key)) && claims.aud === service && claims.exp > Date.now() / 1000 && claims.exp <= Date.now() / 1000 + 86400 && claims.sub.startsWith('mailto:'), 'подпись VAPID верна: ключ, адресат и срок')
  need((await mira('POST', '/api/me/push/test')).json.ok && (await came(mac, 2)).said.text === 'Уведомления работают', 'кнопка «Проверить» шлёт пробное')
  await until(() => left() === '0', 3000, 'очередь пуста')

  // ─── Настройки ───
  const phone = login(mira.user, 'Safari, iPhone'), pocket = make('phone')
  await join_(phone, pocket, 'en')
  await notice(mira.user, 'available', lantern)
  need((await came(mac, 3)).said.text === 'Уже можно смотреть' && (await came(pocket)).said.text === 'Ready to watch', 'одно событие — по письму на каждое устройство, на его языке')
  await mira('PATCH', '/api/me/settings', { notify: { off: ['advice'] } })
  await notice(mira.user, 'advice', lantern, { who: 'Лев' })
  await quiet(mac, 3, 'выключенный вид не приходит')
  const hm = m => new Date(Date.now() + m * 60_000).toISOString().slice(11, 16)
  need((await mira('PATCH', '/api/me/settings', { notify: { quiet: { from: '25:99', to: '08:00' } } })).status === 400, 'неверное время не сохраняется')
  await mira('PATCH', '/api/me/settings', { notify: { off: [], quiet: { from: hm(-60), to: hm(60), zone: 'Etc/UTC' } } })
  const seen = await notice(mira.user, 'approved', lantern), kept = await notice(mira.user, 'declined', lantern, { note: 'нет места' })
  await quiet(mac, 3, 'в тихие часы молчим')
  need(left() === '4' && sql('SELECT bool_and(next_at > now() + interval \'50 minutes\') FROM push_queue') === 't', 'отложено до их конца')
  await phone('POST', '/api/notifications/read', { ids: [seen] })
  await mira('PATCH', '/api/me/settings', { notify: { quiet: { zone: 'Mars/Phobos', offset: 0 } } })
  await quiet(mac, 3, 'незнакомый базе пояс заменяет разница с Гринвичем')
  await mira('PATCH', '/api/me/settings', { notify: { quiet: null } })
  need((await came(mac, 4)).said.id === kept && (await came(pocket, 2)).said.id === kept, 'тихие часы сняты — отложенное пришло')
  await quiet(mac, 4, 'прочитанное на другом устройстве не присылается')

  // ─── Доступ ───
  const toy = make('kid')
  await join_(kid, toy)
  await notice(kid.user, 'available', dark)
  await notice(kid.user, 'available', lantern)
  need((await came(toy)).said.title === 'Фонарщик с Верхней улицы', 'детский вход получает своё')
  await quiet(toy, 1, 'о закрытом по возрасту — ни слова')
  sql(`UPDATE users SET blocked_at = now() WHERE id = '${kid.user}'`)
  await notice(kid.user, 'available', lantern)
  await quiet(toy, 1, 'закрыли доступ — больше ничего не приходит')

  // ─── Сбои ───
  pocket.answers.push(503, 429)
  const hard = await notice(mira.user, 'available', lantern)
  await came(mac, 5)
  const third = await came(pocket, 5)
  need(third.said.id === hard && pocket.got[2].status === 503 && third.at - pocket.got[3].at >= 2800, 'служба занята — повторили, а на «подождите» подождали')
  need(new Set(pocket.got.slice(2, 5).map(g => g.headers.topic)).size === 1 && (await devices(mira)).every(d => !d.error), 'повторы заменяют друг друга, после удачи ошибка снята')
  mac.answers.push('silence')
  const from = Date.now()
  await notice(mira.user, 'available', lantern)
  await came(pocket, 6)
  await notice(mira.user, 'available', lantern)
  await came(pocket, 7)
  need(Date.now() - from < 2000, 'молчащая служба не задерживает остальных')
  await until(() => mac.got.length >= 7, 15_000, 'молчавшая служба дождалась повтора')
  mac.answers.push(500)
  await notice(mira.user, 'available', lantern)
  mac.answers.push(500)
  await until(() => mac.got.filter(g => g.status === 500).length === 1, 5000, 'первая неудача')
  await sleep(300)
  sql(`UPDATE push_queue SET tries = 5 WHERE session_id = '${mira.id}'`)
  await until(() => left() === '0', 5000, 'повторы кончились')
  need(mac.got.filter(g => g.status === 500).length === 2 && (await devices(mira)).find(d => d.current).error.includes('500'), 'повторы не бесконечны, а у устройства видно почему')
  pocket.answers.push(410)
  await notice(mira.user, 'available', lantern)
  await until(async () => (await devices(mira)).length === 1, 5000, 'устройство убрано')
  need((await phone('GET', '/api/me')).status === 200, 'умершая подписка убрана, а вход остался')
  need((await phone('PUT', '/api/me/push', { web: pocket.sub, renew: true })).status === 404 && (await join_(phone, pocket)).status === 204, 'сама она не возвращается — только по просьбе человека')

  // ─── Дополнение и перезапуск ───
  await until(() => left() === '0', 5000, 'очередь пуста')
  const n = mac.got.length, m = pocket.got.length
  const series = await notice(mira.user, 'episode', lantern, { episodes: [[1, 1]] })
  await came(mac, n + 1)
  sql(`UPDATE notifications SET at = now(), data = '{"episodes": [[1, 1], [1, 2]]}' WHERE id = '${series}'`)
  await wake()
  const more = await came(mac, n + 2)
  need(more.said.text.includes('1–2') && more.headers.topic === mac.got[n].headers.topic, 'дополненное уведомление заменяет прежнее')
  await came(pocket, m + 2)
  await until(() => left() === '0', 5000, 'очередь пуста')
  pocket.answers.push(503)
  const late = await notice(mira.user, 'available', lantern)
  await came(mac, n + 3); await came(pocket, m + 3)
  await stop(); await start()
  need((await came(pocket, m + 4)).said.id === late, 'недосланное ушло после перезапуска')
  await quiet(mac, n + 3, 'а досланное второй раз не пришло')
  need((await mira('GET', '/api/me/push')).json.key === state.key, 'ключ сервера тот же')
  const raw = sql('SELECT string_agg(secret, \' \') FROM push_keys') + sql('SELECT string_agg(address, \' \') FROM push_devices')
  need(raw.split(' ').every(s => s.startsWith('v1.')) && !raw.includes('127.0.0.1'), 'ключ и адреса лежат в базе зашифрованными')

  // ─── Вышли ───
  await phone('POST', '/api/auth/logout')
  await notice(mira.user, 'available', lantern)
  await came(mac, n + 4)
  await quiet(pocket, m + 4, 'вышли на телефоне — телефон молчит')
  const other = login(lev.user)
  await join_(other, mac)
  need(!(await devices(mira)).length && (await devices(other)).length === 1, 'в том же браузере вошёл другой — подписка теперь его')
  await notice(mira.user, 'available', lantern)
  await quiet(mac, n + 4, 'и чужого он не получает')
  need((await mira('DELETE', `/api/me/push/${other.id}`)).status === 204 && (await devices(other)).length === 1 && (await lev('DELETE', `/api/me/push/${other.id}`)).status === 204 && !(await devices(other)).length, 'убрать можно только своё устройство')

  // ─── Apple ───
  const app = login(mira.user, 'iPhone Миры', 'ios')
  const token = 'ab'.repeat(32), join2 = t => app('PUT', '/api/me/push', { apple: { token: t, topic: 'rest.daly.cinema' } })
  need((await join2(token)).status === 404, 'без ключа Apple адрес приложения не нужен')
  const pem = p8.privateKey.export({ type: 'pkcs8', format: 'pem' })
  const wrong = await root('PUT', '/api/admin/push/apple', { key: 'привет', keyId: 'KEY1234567', teamId: 'TEAM123456' })
  need(wrong.status === 400 && wrong.json.error.field === 'key' && (await mira('GET', '/api/admin/push')).status === 403, 'неверный ключ не сохранить, а чужим раздел закрыт')
  need((await root('PUT', '/api/admin/push/apple', { key: pem, keyId: 'KEY1234567', teamId: 'TEAM123456' })).status === 204, 'ключ .p8 принят')
  const shown = await root('GET', '/api/admin/push')
  need(shown.json.key.keyId === 'KEY1234567' && !shown.text.includes(pem.split('\n')[1]) && !sql('SELECT string_agg(secret, \' \') FROM push_keys').includes(pem.split('\n')[1]), 'сам ключ обратно не показан и зашифрован')
  need((await app('GET', '/api/me/push')).json.apple && (await join2('../x')).status === 400 && (await join2(token)).status === 204, 'приложение узнаёт о ключе и присылает адрес')
  apple.answer = (t, sandbox) => (sandbox ? [200] : [400, 'BadDeviceToken'])
  await notice(mira.user, 'invite', lantern, { who: 'Лев', room: '019b0000-0000-7000-8000-000000000001' })
  const note = await until(() => apple.got.find(g => g.status === 200), 5000, 'письмо Apple')
  const bearer = note.headers.authorization.slice(7)
  need(note.sandbox && note.body.aps.alert.title === 'Фонарщик с Верхней улицы' && note.body.href.includes('?room=') && note.headers['apns-topic'] === 'rest.daly.cinema' && note.headers['apns-push-type'] === 'alert', 'письмо Apple пришло; сборка разработчика нашла свой адрес')
  need(signed(bearer, p8.publicKey) && open(bearer.split('.')[0]).kid === 'KEY1234567' && open(bearer.split('.')[1]).iss === 'TEAM123456', 'подпись ключом .p8 верна')
  await notice(mira.user, 'available', lantern)
  await until(() => apple.got.length >= 3, 5000, 'второе письмо')
  need(apple.got.length === 3 && apple.got[2].sandbox && apple.got[2].headers.authorization === note.headers.authorization, 'адрес запомнен, подпись не выдаётся заново')
  apple.answer = () => [403, 'InvalidProviderToken']
  need(!(await app('POST', '/api/me/push/test')).json.ok && (await root('GET', '/api/admin/push')).json.key.error.includes('InvalidProviderToken') && (await devices(app)).length === 1, 'Apple не принял ключ — видно администратору, устройство на месте')
  apple.answer = () => [410, 'Unregistered']
  await app('POST', '/api/me/push/test')
  need(!(await devices(app)).length, 'приложение удалили с телефона — устройство убрано')
  await root('DELETE', '/api/admin/push/apple')
  need(!(await app('GET', '/api/me/push')).json.apple, 'ключ убран — в приложениях всё как раньше')

  // ─── Чужие адреса ───
  await stop(); await start({ DALYCINEMA_PUSH_HOME: '' })
  const evil = endpoint => mira('PUT', '/api/me/push', { web: { ...mac.sub, endpoint } })
  const refused = await Promise.all([mac.sub.endpoint, 'https://127.0.0.1/x', 'https://192.168.1.1/x', 'https://[::1]/x', 'https://169.254.169.254/latest', 'http://push.example/x', 'file:///etc/passwd', 'https://a:b@push.example/x'].map(evil))
  need(refused.every(r => r.status === 400), 'адрес подписки — только https и только наружу')
  const calls = mac.got.length
  need((await evil(`https://localhost:${web.address().port}/p/mac`)).status === 204 && !(await mira('POST', '/api/me/push/test')).json.ok && mac.got.length === calls, 'имя, ведущее в домашнюю сеть, останавливает сама отправка')
  await stop(); await start({ DALYCINEMA_SECRET_KEY: randomBytes(32).toString('hex') })
  const fresh = (await mira('GET', '/api/me/push')).json
  need(fresh.key !== state.key && !fresh.devices.length, 'сменили ключ сервера — подписки сделают заново')
  need(![jwt, 'ab'.repeat(32), '/p/mac', pem.split('\n')[1]].some(s => log.includes(s)) && !/ERROR dalycinema_server::push/.test(log), 'в журнале ни адресов, ни подписей, ни ошибок отправки')
}
catch (e) { failed = true; console.log('✗', e.stack); console.log(log.slice(-1500)) }
finally {
  if (server?.exitCode === null) await stop()
  web.closeAllConnections(); web.close(); apns.close(); apns2.close()
  rmSync(data, { recursive: true, force: true })
  psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`, 'postgres')
}
console.log(failed ? 'есть ошибки' : 'всё в порядке')
process.exit(failed ? 1 : 0)
