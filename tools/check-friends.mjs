#!/usr/bin/env node
// Друзья и чат: общий список на поддельном провайдере входа, дружба без него, приватность, советы, приглашения в комнату,
// сообщения и реакции. Запускает свой сервер на :8598 с отдельной базой; рабочая база не трогается.
//   cargo build -p dalycinema-server && node tools/check-friends.mjs
import { execFileSync, spawn } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const DB = 'dalycinema_check_friends'
const sql = (q, db = DB) => execFileSync('docker', ['exec', 'dalycinema-dev-postgres-1', 'psql', '-U', 'dalycinema', '-d', db, '-Atc', q]).toString().trim()
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-friends-'))
const base = 'http://localhost:8598'
const sleep = ms => new Promise(r => setTimeout(r, ms))
let failed = 0
const need = (ok, what) => { console.log(ok ? '✓' : '✗', what); if (!ok) failed++ }

// ─── Провайдер ───
const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const b64 = v => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url')
const NAMES = { u1: 'Мира', u2: 'Лев', u3: 'Ада', far: 'Дальний друг' }
const idp = { codes: new Map(), person: {}, consent: new Set(), friends: new Set(), asks: new Map(), down: false, calls: [], scopes: true }
const pair = (a, b) => [a, b].sort().join(' ')
const since = '2026-01-02T03:04:05Z'
const card = sub => ({ sub, name: NAMES[sub], picture: null, since })
let issuer = ''
const web = http.createServer((q, r) => {
  const u = new URL(q.url, issuer)
  const json = (v, s = 200) => r.writeHead(s, { 'content-type': 'application/json' }).end(JSON.stringify(v))
  if (u.pathname === '/.well-known/openid-configuration') return json({ issuer, authorization_endpoint: `${issuer}/authorize`, token_endpoint: `${issuer}/token`, jwks_uri: `${issuer}/jwks`, scopes_supported: ['openid', 'email', 'profile', 'friends'], friends_endpoint: `${issuer}/oauth/friends`, token_endpoint_auth_methods_supported: ['client_secret_post', 'client_secret_basic'] })
  if (u.pathname === '/jwks') return json({ keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'k1', use: 'sig', alg: 'RS256' }] })
  if (u.pathname.startsWith('/oauth/friends/')) {
    const [sub, other] = u.pathname.slice(15).split('/').map(decodeURIComponent)
    idp.calls.push(`${q.method} ${sub} ${other ?? ''}`.trim())
    if (idp.down) return json({ error: 'server_error' }, 500)
    if (q.headers.authorization !== `Basic ${Buffer.from('dalycinema:test-secret').toString('base64')}`) return json({ error: 'invalid_client' }, 401)
    if (!NAMES[sub]) return json({ error: 'not_found' }, 404)
    if (!idp.consent.has(sub)) return json({ error: 'insufficient_scope' }, 403)
    if (other === 'invite') return json({ code: `code-${sub}`, url: `${issuer}/friends/code-${sub}` })
    if (q.method === 'GET') {
      const asks = [...idp.asks].map(([k, v]) => [...k.split('>'), v])
      return json({
        friends: Object.keys(NAMES).filter(s => idp.friends.has(pair(s, sub)) && s !== sub).map(card),
        incoming: asks.filter(a => a[1] === sub && !a[2].declined).map(a => card(a[0])),
        outgoing: asks.filter(a => a[0] === sub).map(a => card(a[1])),
      })
    }
    if (q.method === 'PUT') {
      if (idp.friends.has(pair(sub, other)) || idp.asks.delete(`${other}>${sub}`)) {
        idp.friends.add(pair(sub, other)); idp.asks.delete(`${sub}>${other}`)
        return json({ relation: 'friend' })
      }
      if (!idp.asks.has(`${sub}>${other}`)) idp.asks.set(`${sub}>${other}`, { declined: false })
      return json({ relation: 'outgoing' })
    }
    idp.friends.delete(pair(sub, other)); idp.asks.delete(`${sub}>${other}`)
    if (idp.asks.has(`${other}>${sub}`)) idp.asks.get(`${other}>${sub}`).declined = true
    return r.writeHead(204).end()
  }
  let body = ''
  q.on('data', d => { body += d }).on('end', () => {
    const f = new URLSearchParams(body)
    const asked = idp.codes.get(f.get('code'))
    if (!asked || createHash('sha256').update(f.get('code_verifier') ?? '').digest('base64url') !== asked.challenge) return json({ error: 'invalid_grant' }, 400)
    const now = Math.floor(Date.now() / 1000)
    const head = `${b64({ alg: 'RS256', kid: 'k1', typ: 'JWT' })}.${b64({ iss: issuer, aud: 'dalycinema', iat: now, exp: now + 300, nonce: asked.nonce, ...idp.person })}`
    json({ access_token: 'a', token_type: 'Bearer', id_token: `${head}.${sign('sha256', Buffer.from(head), privateKey).toString('base64url')}` })
  })
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))
issuer = `http://127.0.0.1:${web.address().port}`

let lastScope = ''
async function login(sub, more = {}) {
  idp.person = { sub, name: NAMES[sub], ...more }
  const a = await fetch(`${base}/api/auth/oidc/login`, { redirect: 'manual' })
  const to = new URL(a.headers.get('location'))
  lastScope = to.searchParams.get('scope')
  const code = randomBytes(12).toString('hex')
  idp.codes.set(code, { challenge: to.searchParams.get('code_challenge'), nonce: to.searchParams.get('nonce') })
  const b = await fetch(`${base}/api/auth/oidc/callback?code=${code}&state=${to.searchParams.get('state')}`, { redirect: 'manual', headers: { cookie: a.headers.getSetCookie().map(c => c.split(';')[0]).join('; ') } })
  const cookie = b.headers.getSetCookie().map(c => c.split(';')[0]).filter(c => !c.endsWith('=')).join('; ')
  const as = async (method, path, body) => {
    const r = await fetch(base + path, { method, headers: { cookie, 'origin': base, 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
    return { status: r.status, json: await r.json().catch(() => null) }
  }
  return Object.assign(as, { cookie, id: (await as('GET', '/api/me')).json.id })
}
/** Место в комнате */
async function sit(who, room) {
  const ws = new WebSocket(`${base.replace('http', 'ws')}/api/rooms/${room}/live`, { headers: { cookie: who.cookie, origin: base } })
  const me = { ws, chat: [], packs: 0, faces: [], hushed: [], say: m => ws.send(JSON.stringify(m)) }
  ws.addEventListener('message', (e) => {
    const m = JSON.parse(e.data)
    if (m.type === 'chat') { me.packs++; me.chat.push(...m.messages) }
    if (m.type === 'react') me.faces.push(m)
    if (m.type === 'hush') me.hushed.push(m.text)
  })
  await new Promise((ok, no) => { ws.addEventListener('open', ok); ws.addEventListener('error', no) })
  return me
}
const until = async (f, ms = 4000) => { for (const end = Date.now() + ms; Date.now() < end;) { const v = await f(); if (v) return v; await sleep(50) } return null }

sql(`DROP DATABASE IF EXISTS ${DB}`, 'postgres')
sql(`CREATE DATABASE ${DB}`, 'postgres')
mkdirSync(join(tmp, 'movies/Demo Film (2024)'), { recursive: true })
execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=24:d=20', '-f', 'lavfi', '-i', 'sine=440:d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-c:a', 'aac', join(tmp, 'movies/Demo Film (2024)/Demo Film (2024).mkv')])
const server = spawn(join(root, 'target/debug/dalycinema'), { cwd: tmp, stdio: ['ignore', 'ignore', 'inherit'], env: { PATH: process.env.PATH, HOME: process.env.HOME, RUST_LOG: 'error', DALYCINEMA_DATABASE_URL: `postgres://dalycinema:dalycinema@localhost:5500/${DB}`, DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: '127.0.0.1:8598', DALYCINEMA_DATA_DIR: join(tmp, 'data'), DALYCINEMA_MEDIA_ROOTS: tmp, DALYCINEMA_OIDC_ISSUER: issuer, DALYCINEMA_OIDC_CLIENT_ID: 'dalycinema', DALYCINEMA_OIDC_CLIENT_SECRET: 'test-secret' } })
try {
  for (let i = 0; i < 60; i++) { if (await fetch(`${base}/api/health`).then(r => r.ok, () => false)) break; await sleep(200) }
  const mira = await login('u1', { roles: ['admin'] })
  need(lastScope === 'openid email profile friends', 'доступ к друзьям просим, раз провайдер их ведёт')
  const lev = await login('u2'), ada = await login('u3')
  for (const p of [lev, ada]) sql(`UPDATE users SET roles = '{viewer}' WHERE id = '${p.id}'`)
  const lib = (await mira('POST', '/api/admin/libraries', { name: 'Фильмы', kind: 'movies', path: join(tmp, 'movies') })).json
  await mira('POST', `/api/admin/libraries/${lib.id}/scan`)
  const film = await until(async () => (await mira('GET', '/api/titles')).json.items?.[0], 15_000)
  need(film, 'фильм на месте')

  const all = async who => (await who('GET', '/api/friends')).json
  const news = async (who, kind) => (await who('GET', '/api/notifications')).json.items.filter(n => n.kind === kind)

  // ─── Без согласия ───
  need((await all(mira)).shared === 'login', 'входил раньше — список просит войти заново')
  const found = (await mira('GET', `/api/friends/search?q=${encodeURIComponent('ле')}`)).json
  need(found.length === 1 && found[0].name === 'Лев' && found[0].relation === 'none' && !(await mira('GET', '/api/friends/search?q=%D0%BB')).json.length, 'человек сервера находится по имени, а весь список одной буквой не отдаётся')
  need((await mira('PUT', `/api/friends/${lev.id}`)).json.relation === 'outgoing' && (await mira('PUT', `/api/friends/${mira.id}`)).status === 400, 'запрос отправлен, с собой не дружат')
  need((await news(lev, 'friend'))[0]?.title === 'Мира', 'о запросе пришло уведомление')
  need((await mira('POST', `/api/friends/${lev.id}/advice`, { titleId: film.id })).status === 404, 'пока не друзья, советовать нельзя')
  idp.consent.add('u1'); idp.consent.add('u2'); idp.consent.add('u3')
  idp.friends.add(pair('u1', 'far'))
  need((await lev('PUT', `/api/friends/${mira.id}`)).json.relation === 'friend' && (await news(mira, 'friend'))[0]?.text === 'Теперь вы друзья', 'встречное согласие — сразу друзья')

  // ─── Общий список ───
  let m = await all(mira)
  need(m.shared === 'on' && m.link === `${issuer}/friends/code-u1` && m.provider, 'согласие дано — список общий, и есть ссылка для друзей')
  need(m.friends.length === 1 && m.friends[0].id === lev.id && m.friends[0].here, 'друг на месте')
  need(m.away.length === 1 && m.away[0].name === 'Дальний друг', 'друг, которого на сервере нет, виден отдельно')
  need(await until(() => idp.friends.has(pair('u1', 'u2'))), 'дружба, заключённая здесь, дошла до провайдера')
  idp.asks.set('u3>u1', { declined: false })
  await mira('DELETE', `/api/friends/${m.away[0].id}`)
  need(!idp.friends.has(pair('u1', 'far')), 'друга не с этого сервера тоже можно убрать')
  m = await all(mira)
  need(m.incoming.length === 1 && m.incoming[0].id === ada.id && !m.away.length && (await news(mira, 'friend')).some(n => n.title === 'Ада' && n.text === 'Хочет дружить'), 'запрос из другого приложения виден здесь, о нём сказали')
  await mira('DELETE', `/api/friends/${ada.id}`)
  need(!(await all(mira)).incoming.length && (await all(ada)).outgoing.length === 1, 'отказ виден только отказавшей')
  idp.down = true
  need((await mira('DELETE', `/api/friends/${lev.id}`)).status === 503 && (await all(mira)).friends.length === 1, 'провайдер не отвечает — общая дружба цела, и об этом сказано')
  idp.down = false
  await mira('PUT', `/api/friends/${ada.id}`)
  need((await all(mira)).friends.length === 2 && idp.friends.has(pair('u1', 'u3')), 'передумала — приняла прежний запрос')
  idp.friends.delete(pair('u1', 'u3'))
  await mira('DELETE', `/api/friends/${ada.id}`)
  need((await all(mira)).friends.length === 1, 'в другом приложении раздружились — здесь тоже')

  // ─── Что видно другу ───
  need((await mira('POST', `/api/friends/${lev.id}/advice`, { titleId: film.id, note: '  конец —  огонь ' })).status === 204, 'совет ушёл')
  const advice = (await news(lev, 'advice'))[0]
  need(advice?.href === `/title/${film.id}` && advice.text === 'Мира советует посмотреть: конец — огонь', 'и пришёл словами друга')
  sql(`UPDATE users SET max_age = 6 WHERE id = '${lev.id}'`)
  need((await mira('POST', `/api/friends/${lev.id}/advice`, { titleId: film.id })).json?.error.code === 'friend_closed', 'то, что другу закрыто, не советуют')
  sql(`UPDATE users SET max_age = NULL WHERE id = '${lev.id}'`)
  sql(`INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms, watched) VALUES ('${lev.id}', '${film.id}', 0, 20000, true)`)
  const ofTitle = async () => (await mira('GET', `/api/titles/${film.id}/friends`)).json
  need((await ofTitle())[0]?.state === 'watched' && (await mira('GET', `/api/friends/${lev.id}`)).json.recent.length === 1, 'на странице фильма и друга видно, что он смотрел')
  need((await ada('GET', `/api/friends/${lev.id}`)).status === 404 && !(await ada('GET', `/api/titles/${film.id}/friends`)).json.length, 'не другу этого не видно')

  // ─── Комната ───
  const room = (await mira('POST', '/api/rooms', { titleId: film.id })).json
  need((await mira('POST', `/api/rooms/${room.id}/invite`, { userId: lev.id })).status === 403, 'звать может тот, кто сам в комнате')
  const a = await sit(mira, room.id)
  await until(async () => (await mira('GET', `/api/rooms/${room.id}`)).json.people.length)
  need((await mira('POST', `/api/rooms/${room.id}/invite`, { userId: lev.id })).status === 204 && (await news(lev, 'invite'))[0]?.href === `/watch/${film.id}?room=${room.id}`, 'приглашение ведёт прямо в комнату')
  need((await mira('POST', `/api/rooms/${room.id}/invite`, { userId: ada.id })).status === 404, 'звать можно только друзей')
  const l = (await lev('GET', '/api/friends')).json.friends[0]
  need(l.online && l.watching?.roomId === room.id && l.watching.title.id === film.id, 'друг видит, что она смотрит и куда войти')
  await mira('PATCH', '/api/me/settings', { friendsSee: false })
  const hidden = (await lev('GET', '/api/friends')).json.friends[0]
  need(!hidden.online && !hidden.watching && !hidden.lastSeenAt && (await lev('GET', `/api/friends/${mira.id}`)).json.open === false, 'скрыла — друг не видит ни просмотра, ни когда была')

  // ─── Чат ───
  a.say({ type: 'chat', text: '  Поехали!\u0007 ' })
  a.say({ type: 'chat', text: '   ' })
  a.say({ type: 'chat', text: 'я'.repeat(900) })
  need(await until(() => a.chat.length === 2) && a.chat[0].text === 'Поехали!' && a.chat[0].name === 'Мира' && a.chat[1].text.length === 500, 'сообщение без лишних знаков, пустое не уходит, длинное обрезано')
  const b = await sit(lev, room.id)
  need(await until(() => b.chat.length === 2) && b.packs === 1, 'вошедший позже видит разговор')
  b.say({ type: 'chat', text: '<b>привет</b>' })
  need(await until(() => a.chat.at(-1).text === '<b>привет</b>' && a.chat.at(-1).by === lev.id), 'ответ дошёл')
  b.say({ type: 'react', emoji: '🔥' }); b.say({ type: 'react', emoji: 'реклама' })
  need(await until(() => a.faces.length) && (await sleep(200), a.faces.length === 1) && a.faces[0].by === lev.id, 'реакция дошла, а чужое слово вместо неё — нет')
  for (let i = 0; i < 12; i++) b.say({ type: 'chat', text: `раз ${i}` })
  need(await until(() => b.hushed.length === 5) && b.hushed[0] === 'раз 7', 'слишком частое не уходит и возвращается автору')
  a.ws.close(); b.ws.close()
} finally {
  server.kill()
  await new Promise(r => server.once('exit', r))
  sql(`DROP DATABASE IF EXISTS ${DB}`, 'postgres')
  rmSync(tmp, { recursive: true, force: true })
  web.close(); web.closeAllConnections()
}
process.exit(failed ? 1 : 0)
