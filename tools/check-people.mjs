#!/usr/bin/env node
// Люди и управление сервером вживую: приглашения, пределы, блокировка и срок, обрыв просмотра, личное, журналы,
// ключи API, перенос настроек и резервная копия. Запускает свой сервер на :8631 с отдельными базами
// dalycinema_check_people*; рабочая база не трогается. Нужны ffmpeg и Postgres из `make up`.
//   cargo build -p dalycinema-server && node tools/check-people.mjs
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const base = 'http://localhost:8631'
const DB = 'dalycinema_check_people'
const psql = (db, ...args) => execFileSync('docker', ['exec', '-i', 'dalycinema-dev-postgres-1', 'psql', '-U', 'dalycinema', '-d', db, '-qAt', '-v', 'ON_ERROR_STOP=1', ...args], { stdio: 'pipe' }).toString().trim()
const sql = (q, db = DB) => psql(db, '-c', q)
const sleep = ms => new Promise(r => setTimeout(r, ms))
let passed = 0
const failed = []
const need = (ok, what, saw = '') => { console.log(ok ? '✓' : '✗', what); if (ok) passed++; else { failed.push(what); if (saw !== '') console.log('   ', String(typeof saw === 'string' ? saw : JSON.stringify(saw)).slice(0, 600)) } }
async function until(check, ms, what) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const v = await check(); if (v) return v }
  throw new Error(`не дождались: ${what}`)
}

// ─── Поддельный провайдер входа ───
const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const b64 = v => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url')
const codes = new Map()
let issuer = ''
const idp = http.createServer((q, r) => {
  const u = new URL(q.url, issuer)
  const json = (v, s = 200) => r.writeHead(s, { 'content-type': 'application/json' }).end(JSON.stringify(v))
  if (u.pathname === '/.well-known/openid-configuration') return json({ issuer, authorization_endpoint: `${issuer}/authorize`, token_endpoint: `${issuer}/token`, userinfo_endpoint: `${issuer}/userinfo`, jwks_uri: `${issuer}/jwks`, response_types_supported: ['code'], id_token_signing_alg_values_supported: ['RS256'], token_endpoint_auth_methods_supported: ['client_secret_post'], code_challenge_methods_supported: ['S256'] })
  if (u.pathname === '/jwks') return json({ keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'k1', use: 'sig', alg: 'RS256' }] })
  // Токен доступа — тот же код: по нему и узнаём, о ком спрашивают
  if (u.pathname === '/userinfo') return json(codes.get(q.headers.authorization.slice(7)).person)
  let body = ''
  q.on('data', d => { body += d }).on('end', () => {
    const code = new URLSearchParams(body).get('code')
    const asked = codes.get(code)
    if (!asked) return json({ error: 'invalid_grant' }, 400)
    const now = Math.floor(Date.now() / 1000)
    const head = `${b64({ alg: 'RS256', kid: 'k1', typ: 'JWT' })}.${b64({ iss: issuer, aud: 'dalycinema', iat: now, exp: now + 300, nonce: asked.nonce, ...asked.person })}`
    json({ access_token: code, token_type: 'Bearer', id_token: `${head}.${sign('sha256', Buffer.from(head), privateKey).toString('base64url')}` })
  })
}).listen(0, '127.0.0.1')
await new Promise(r => idp.once('listening', r))
issuer = `http://127.0.0.1:${idp.address().port}`

// ─── Люди и запросы ───
/** Всё, что не должно попасть ни в журналы, ни в файлы */
const secrets = []
const asker = headers => async (method, path, body, extra = {}) => {
  const r = await fetch(base + path, { method, redirect: 'manual', headers: { ...headers, 'origin': base, ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...extra }, body: body === undefined ? undefined : JSON.stringify(body) })
  const bytes = Buffer.from(await r.arrayBuffer())
  const text = bytes.toString()
  let json = null
  try { json = JSON.parse(text) } catch { /* не JSON */ }
  return { status: r.status, headers: r.headers, bytes, text, json, code: json?.error?.code, message: json?.error?.message }
}
const anyone = asker({})
/** Вход через провайдера, как в браузере. `also` — cookie уже вошедшего */
async function enter(person, { invite, also = '' } = {}) {
  const a = await fetch(`${base}/api/auth/oidc/login?next=%2Fmovies${invite ? `&invite=${invite}` : ''}`, { redirect: 'manual', headers: { cookie: also } })
  const flow = a.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
  const to = new URL(a.headers.get('location'))
  const code = randomBytes(24).toString('base64url')
  secrets.push(code)
  codes.set(code, { nonce: to.searchParams.get('nonce'), person })
  const b = await fetch(`${base}/api/auth/oidc/callback?code=${code}&state=${to.searchParams.get('state')}`, { redirect: 'manual', headers: { cookie: `${also}; ${flow}` } })
  const cookie = b.headers.getSetCookie().map(c => c.split(';')[0]).filter(c => c.startsWith('dc_session=') || (!c.includes('oidc') && !c.endsWith('='))).join('; ')
  return { cookie, to: b.headers.get('location'), sent: a.headers.get('location') + flow, as: asker({ cookie }) }
}
/** Человек сразу в базе; каждый вызов `device()` — его новое устройство с токеном */
function add(name, roles = 'viewer', limits = {}) {
  const id = sql(`INSERT INTO users (name, roles, limits) VALUES ('${name}', '{${roles}}', '${JSON.stringify(limits)}') RETURNING id`)
  const device = (label = 'Телефон') => {
    const token = randomBytes(32).toString('base64url')
    secrets.push(token)
    const sid = sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode('${createHash('sha256').update(token).digest('hex')}', 'hex'), '${id}', '${label}', 'web', now() + interval '1 hour') RETURNING id`)
    return Object.assign(asker({ authorization: `Bearer ${token}` }), { sid, token })
  }
  return { id, name, device }
}

// ─── Сервер ───
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-people-'))
const [media, data] = [join(tmp, 'media', 'movies'), join(tmp, 'data')]
mkdirSync(media, { recursive: true })
const password = randomBytes(24).toString('hex')
const secretKey = randomBytes(32).toString('hex')
secrets.push(password, secretKey, 'test-secret-of-client', 'tmdb-key-0123456789abcdef', 'source-key-0123456789')
const env = (db, key = secretKey) => ({
  PATH: process.env.PATH, HOME: process.env.HOME, DALYCINEMA_LOG: 'info,dalycinema_server=debug,tower_http=trace,sqlx=warn', DALYCINEMA_DATABASE_URL: `postgres://dalycinema:dalycinema@localhost:5500/${db}`,
  DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: '127.0.0.1:8631', DALYCINEMA_DATA_DIR: data, DALYCINEMA_MEDIA_ROOTS: join(tmp, 'media'), DALYCINEMA_SECRET_KEY: key, DALYCINEMA_ADMIN_PASSWORD: password,
  DALYCINEMA_OIDC_ISSUER: issuer, DALYCINEMA_OIDC_CLIENT_ID: 'dalycinema', DALYCINEMA_OIDC_CLIENT_SECRET: 'test-secret-of-client',
})
const bin = join(root, 'target/debug/dalycinema')
let output = ''
async function start(db) {
  const p = spawn(bin, { cwd: tmp, stdio: ['ignore', 'pipe', 'pipe'], env: env(db) })
  p.stdout.on('data', d => { output += d })
  p.stderr.on('data', d => { output += d })
  await until(() => fetch(`${base}/api/health`).then(r => r.ok, () => false), 20_000, 'сервер поднялся')
  return p
}
const stop = async (p) => { if (p?.exitCode === null) { p.kill(); await new Promise(r => p.once('exit', r)) } }
const restore = (db, file, key, ...args) => spawnSync(bin, ['restore', file, ...args], { cwd: tmp, env: env(db, key), encoding: 'utf8' })
for (const db of [DB, `${DB}_2`]) { sql(`DROP DATABASE IF EXISTS ${db}`, 'postgres'); sql(`CREATE DATABASE ${db}`, 'postgres') }

const ff = args => execFileSync('ffmpeg', ['-v', 'error', '-y', ...args])
const noisy = ['-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=24:d=40,noise=alls=60:allf=t', '-f', 'lavfi', '-i', 'sine=440:d=40', '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '20', '-g', '48', '-pix_fmt', 'yuv420p', '-c:a', 'aac']
ff([...noisy, '-movflags', '+faststart', join(media, 'Quiet Harbour (2024).mp4')])
ff(['-i', join(media, 'Quiet Harbour (2024).mp4'), '-c', 'copy', join(media, 'Slow Tide (2023).mkv')])
const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }

let server
try {
  server = await start(DB)
  const signed = await anyone('POST', '/api/auth/password', { password })
  const rootCookie = signed.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
  const admin = asker({ cookie: rootCookie })
  const ok = async (...a) => { const r = await admin(...a); if (r.status >= 300) throw new Error(`${a[0]} ${a[1]}: ${r.status} ${r.text}`); return r.json }
  const owner = (await ok('GET', '/api/me')).id

  // ─── Обзор пустого сервера ───
  const empty = await ok('GET', '/api/admin/overview')
  need(empty.setup?.find(s => s.key === 'library' && !s.done && !s.optional) && empty.activity.length === 14 && empty.playing.length === 0 && empty.storage[0].totalBytes > 0, 'обзор нового сервера: первые шаги, две недели, диски', empty)
  need(empty.attention.some(a => a.kind === 'tmdb' && a.link === '/admin/settings/info'), 'внимание: нет ключа TMDB', empty.attention)
  const library = await ok('POST', '/api/admin/libraries', { name: 'Кино', kind: 'movies', path: media })
  const titles = await until(async () => { const t = (await ok('GET', '/api/titles?limit=50')).items; return t.length === 2 && t }, 20_000, 'фильмы нашлись')
  const [harbour, tide] = ['Quiet Harbour', 'Slow Tide'].map(n => titles.find(t => t.title === n))
  await until(async () => { const j = await ok('GET', '/api/admin/jobs'); return !j.running.length && !j.queued }, 60_000, 'файлы разобраны')

  const play = (as, title = harbour, more = {}) => as('POST', '/api/playback', { titleId: title.id, caps, ...more })
  const report = (as, id, positionMs = 1000, state = 'playing') => as('POST', `/api/playback/${id}/progress`, { positionMs, state })
  const person = id => ok('GET', `/api/admin/users/${id}`)
  const edit = (id, patch) => ok('PATCH', `/api/admin/users/${id}`, patch)

  // ─── Наборы ───
  const presets = await ok('GET', '/api/admin/presets')
  need(presets.map(p => p.name).join() === 'Друг,Помощник,Зритель,Детский' && presets.every(p => p.builtin) && presets[3].maxAge === 12 && presets[0].roles.join() === 'finder,viewer', 'готовые наборы доступа', presets)
  const own = await ok('POST', '/api/admin/presets', { name: 'Соседи', roles: ['viewer'], libraryIds: [library.id], limits: { streams: 2 } })
  need(own.limits.streams === 2 && own.limits.transcode === true && !own.builtin, 'свой набор', own)
  need((await admin('POST', '/api/admin/presets', { name: 'соседи', roles: ['viewer'] })).code === 'name_taken' && (await admin('DELETE', `/api/admin/presets/${presets[0].id}`)).code === 'builtin', 'одинаковые названия и удаление встроенного — отказ')
  need((await admin('POST', '/api/admin/presets', { name: 'Хозяева', roles: ['admin'] })).json.error.field === 'roles', 'прав администратора набор не даёт')

  // ─── Приглашения ───
  const guest = presets.find(p => p.name === 'Зритель')
  need((await admin('POST', '/api/admin/invites', { roles: ['admin'] })).json.error.field === 'roles', 'прав администратора приглашение не даёт')
  const make = async (body) => { const i = await ok('POST', '/api/admin/invites', body); const code = i.url.split('/join/')[1]; secrets.push(code); return { ...i, code } }
  const once = await make({ name: 'Гости', presetId: guest.id, accessDays: 30, uses: 1, expiresInDays: 7 })
  need(once.url.startsWith(`${base}/join/`) && once.code.length >= 40 && once.limits.streams === 1 && once.roles.join() === 'viewer', 'приглашение берёт заготовку из набора', once)
  const listed = await admin('GET', '/api/admin/invites')
  need(!listed.text.includes(once.code) && !listed.json[0].url && !sql('SELECT row_to_json(i) FROM invites i').includes(once.code), 'ссылка показана один раз, в базе — только хеш')
  const page = await anyone('GET', `/api/invites/${once.code}`)
  need(page.json.serverName === 'DalyCinema' && page.json.invitedBy === 'Владелец' && Date.parse(page.json.expiresAt) > Date.now() && page.headers.get('referrer-policy') === 'no-referrer', 'страница приглашения без входа', page.text)
  const wrong = await anyone('GET', '/api/invites/нет-такого')
  need(wrong.status === 404 && /приглашение/.test(wrong.message), 'негодный код — понятный ответ', wrong.text)
  const crowd = await Promise.all([1, 2, 3, 4, 5, 6].map(n => enter({ sub: `crowd${n}`, name: `Гость ${n}` }, { invite: once.code })))
  const inside = crowd.filter(c => c.to === '/movies')
  need(inside.length === 1 && crowd.filter(c => c.to === '/login?error=invite').length === 5 && sql("SELECT count(*) FROM users WHERE subject LIKE 'crowd%'") === '1', 'шестеро по одноразовой ссылке сразу: вошёл один, лишних записей нет', crowd.map(c => c.to))
  need(crowd.every(c => !c.sent.includes(once.code)), 'код не уходит ни провайдеру, ни в открытую cookie')
  const invited = (await inside[0].as('GET', '/api/me')).json
  const row = await person(invited.id)
  need(invited.roles.join() === 'viewer' && row.invitedBy === 'Владелец' && row.limits.requestsPerWeek === 3 && Math.abs(Date.parse(row.accessUntil) - Date.now() - 30 * 864e5) < 6e4 && row.status === 'active', 'доступ открылся сразу, с пределами и сроком', row)
  need((await ok('GET', '/api/admin/invites'))[0].people[0].id === invited.id && (await ok('GET', '/api/admin/invites'))[0].used === 1, 'видно, кто пришёл')
  const again = await enter({ sub: `crowd${crowd.indexOf(inside[0]) + 1}`, name: 'Гость' }, { invite: once.code })
  need(again.to === '/movies', 'тот же человек по той же ссылке просто входит')

  const mira = { sub: 'mira', name: 'Мира', email: 'mira@example.com', email_verified: true }
  const waits = await enter(mira)
  const miraId = (await waits.as('GET', '/api/me')).json.id
  need((await ok('GET', '/api/admin/users?status=waiting')).items.map(p => p.id).join() === miraId && (await ok('GET', '/api/admin/overview')).attention.some(a => a.kind === 'people' && a.link === '/admin/people?status=waiting'), 'без приглашения — ждёт доступа, и обзор об этом говорит')
  await edit(miraId, { roles: ['viewer'], maxAge: 16, limits: { streams: 1 } })
  const wide = await make({ roles: ['viewer', 'downloader'], maxAge: null, limits: { streams: null }, uses: null, accessDays: 1, expiresInDays: null })
  need((await enter(mira, { invite: wide.code, also: waits.cookie })).to === '/movies', 'уже вошедший принимает приглашение')
  const widened = await person(miraId)
  need(widened.roles.join() === 'downloader,viewer' && widened.maxAge === 16 && widened.limits.streams === 1 && widened.accessUntil === null, 'имеющему доступ приглашение только добавляет роли', widened)
  await enter(mira, { invite: wide.code })
  need((await ok('GET', '/api/admin/invites')).find(i => i.id === wide.id).used === 1, 'повторный вход места не тратит')
  await edit(miraId, { blocked: true })
  need((await enter(mira, { invite: wide.code })).to === '/movies' && (await person(miraId)).status === 'blocked', 'заблокированному приглашение не помогает')
  await edit(miraId, { blocked: false })
  await ok('DELETE', `/api/admin/invites/${wide.id}`)
  const late = await make({ roles: ['viewer'], uses: 5, expiresInDays: 1 })
  sql(`UPDATE invites SET expires_at = now() - interval '1 second' WHERE id = '${late.id}'`)
  need((await enter({ sub: 'late1', name: 'Опоздавший' }, { invite: wide.code })).to === '/login?error=invite' && (await enter({ sub: 'late2', name: 'Опоздавший' }, { invite: late.code })).to === '/login?error=invite' && (await anyone('GET', `/api/invites/${late.code}`)).status === 404, 'отозванное и просроченное не действуют')
  const tries = []
  for (let i = 0; i < 25; i++) tries.push((await anyone('GET', `/api/invites/x${i}`)).status)
  need(tries.at(-1) === 429, 'перебор кодов ограничен', tries.join())

  // ─── Предел потоков ───
  const anya = add('Аня', 'viewer', { streams: 1 })
  const [phone, tv] = [anya.device('Телефон'), anya.device('Телевизор')]
  const first = await play(phone)
  need(first.status === 200 && first.json.mode === 'direct', 'просмотр начался', first.text)
  const second = await play(tv)
  need(second.status === 409 && second.code === 'streams_limit' && second.json.error.playing?.[0]?.title === 'Quiet Harbour' && second.json.error.playing[0].device === 'Телефон', 'второе устройство — отказ со списком того, что играет', second.text)
  const seek = await Promise.all([play(phone), play(phone, harbour, { quality: '720' })])
  need(seek.every(r => r.status === 200) && (await ok('GET', '/api/admin/overview')).playing.length === 1, 'перемотка, смена качества и повторный запрос второго места не просят', seek.map(r => r.text))
  need((await phone('GET', first.json.url, undefined, { range: 'bytes=0-99' })).status === 206, 'прежний сеанс дослуживает, пока плеер переходит на новый')
  for (const s of seek) await phone('DELETE', `/api/playback/${s.json.id}`)
  await phone('DELETE', `/api/playback/${first.json.id}`)
  const race = await Promise.all([phone, tv, anya.device('Планшет'), anya.device('Ноутбук')].map(d => play(d)))
  need(race.filter(r => r.status === 200).length === 1 && race.filter(r => r.code === 'streams_limit').length === 3, 'четыре устройства сразу: место досталось одному', race.map(r => r.status))
  await admin('DELETE', `/api/admin/users/${anya.id}/sessions`)
  need((await ok('GET', '/api/admin/overview')).playing.length === 0 && (await phone('GET', '/api/me')).status === 401, 'все входы закрыты — просмотр закончился')
  need((await play(admin)).status === 200 && (await play(asker({ cookie: rootCookie }), tide)).status === 200, 'на администратора пределы не действуют')

  // ─── Качество и перекодирование ───
  const low = add('Боря', 'viewer', { height: 720 })
  const small = await play(low.device())
  need(small.json?.decision.video === 'transcode' && /720/.test(small.json.decision.reason) && !small.json.qualities.includes('1080'), 'предел 720p: выше качество не предлагается', small.text)
  const nowLow = (await ok('GET', '/api/admin/overview')).playing.find(p => p.user.id === low.id)
  need(nowLow?.height === 720 && nowLow.video === 'transcode' && nowLow.why && nowLow.device === 'Телефон' && nowLow.durationMs > 39_000, 'обзор показывает, что и почему перекодируется', nowLow)
  need((await play(low.device(), harbour, { quality: '1080' })).json?.decision.video === 'transcode', 'просьба о 1080p предела не обходит')
  await edit(low.id, { limits: { transcode: false } })
  const strict = await play(low.device())
  need(strict.code === 'transcode_off' && /перекодировать/.test(strict.message), 'перекодирование закрыто — понятный отказ', strict.text)
  await edit(low.id, { limits: { height: null } })
  need((await play(low.device(), tide)).json?.decision.video === 'copy', 'без предела качества смотреть можно и без перекодирования')

  // ─── Обрыв идущего просмотра ───
  /** Качает файл медленно, как плеер; `end` — чем кончилось */
  const drip = async (as, url) => {
    const r = await fetch(base + url, { headers: { range: 'bytes=0-' } })
    const total = Number(r.headers.get('content-length'))
    const me = { total, got: 0, end: null }
    const reader = r.body.getReader()
    me.done = (async () => {
      try {
        for (;;) { const { done, value } = await reader.read(); if (done) { me.end = 'whole'; return } me.got += value.length; await sleep(me.fast ? 0 : 60) }
      } catch { me.end = 'cut' }
    })()
    return me
  }
  const sit = (room, as) => new Promise((good, bad) => {
    const ws = new WebSocket(`${base.replace('http', 'ws')}/api/rooms/${room}/live`, { headers: { authorization: `Bearer ${as.token}` } })
    const me = { closed: false }
    ws.addEventListener('message', () => good(me)); ws.addEventListener('close', () => { me.closed = true }); ws.addEventListener('error', () => bad(new Error('комната не открылась')))
  })
  const room = (await ok('POST', '/api/rooms', { titleId: harbour.id })).id
  const cut = async (what, code, act, status = 403) => {
    const p = add(what)
    const d = p.device()
    const [direct, seat] = [await play(d), await sit(room, d)]
    const flow = await drip(d, direct.json.url)
    await sleep(200)
    await act(p, d)
    flow.fast = true
    await Promise.race([flow.done, sleep(9000)])
    need(flow.end === 'cut' && flow.got < flow.total, `${what}: файл, который уже отдаётся, обрывается`, flow)
    const file = await d('GET', direct.json.url)
    need(file.status === status && file.code === code && file.message, `${what}: дальше — ответ с причиной (${code})`, file.text)
    await until(() => seat.closed, 5000, `${what}: комната закрылась`)
    need(true, `${what}: из комнаты вывело`)
    return { p, d }
  }
  const blocked = await cut('Блокировка', 'blocked', p => edit(p.id, { blocked: true }))
  const denied = await Promise.all([blocked.d('GET', '/api/me'), blocked.d('GET', '/api/titles'), play(blocked.d), blocked.d('POST', '/api/rooms', { titleId: harbour.id }), blocked.d('GET', `/api/images/${randomUuid()}`)])
  need(denied.every(r => r.status === 403 && r.code === 'blocked'), 'заблокированному везде один и тот же ответ', denied.map(r => r.text))
  await edit(blocked.p.id, { blocked: false })
  need((await play(blocked.d)).status === 200, 'разблокировали — то же устройство снова работает')
  const expired = await cut('Срок', 'access_expired', async (p) => { await edit(p.id, { accessUntil: new Date(Date.now() + 1500).toISOString() }); await sleep(1600) })
  need((await expired.d('GET', '/api/me')).code === 'access_expired' && (await person(expired.p.id)).status === 'expired', 'после срока — «срок доступа вышел»')
  await cut('Закрытый вход', 'session_closed', (p, d) => ok('DELETE', `/api/admin/users/${p.id}/sessions/${d.sid}`), 410)
  const roleless = add('Без ролей')
  const seen = roleless.device()
  const lost = await play(seen)
  await ok('PUT', `/api/admin/users/${roleless.id}/roles`, { roles: [] })
  need((await seen('GET', lost.json.url)).code === 'no_access', 'сняли все роли — просмотр закончился')

  // Сеанс из сегментов: ответ ждущему запросу — тоже причина
  const vera = add('Вера')
  const veraTv = vera.device('Телевизор')
  const hls = await play(veraTv, tide)
  need(hls.json.mode === 'hls' && (await veraTv('GET', hls.json.url)).status === 200, 'просмотр сегментами идёт')
  const sessionOf = async id => (await ok('GET', '/api/admin/overview')).playing.find(p => p.user.id === id)?.id
  need((await admin('POST', `/api/admin/playing/${await sessionOf(vera.id)}/message`, { text: 'Скоро перезапуск' })).status === 204, 'сообщение зрителю отправлено')
  const told = await report(veraTv, hls.json.id)
  need(told.status === 200 && told.json.message === 'Скоро перезапуск' && (await report(veraTv, hls.json.id)).status === 204, 'плеер получает его один раз', told.text)
  const waitingSegments = Promise.all([0, 1, 2, 3].map(n => veraTv('GET', `/api/playback/${hls.json.id}/hls/v/${n}.m4s`)))
  await admin('DELETE', `/api/admin/playing/${hls.json.id}`, { message: 'Ремонт сервера' })
  const segments = await waitingSegments
  const stopped = await report(veraTv, hls.json.id)
  need(stopped.status === 410 && stopped.code === 'playback_stopped' && stopped.message === 'Ремонт сервера' && segments.every(r => r.status === 200 || r.code === 'playback_stopped'), 'остановлен с сообщением, и ждавшие сегменты отвечают причиной', [stopped.text, ...segments.map(r => r.status)])
  need((await play(veraTv, tide)).status === 200, 'остановленный может начать заново')

  // ─── Заявки и загрузки ───
  const wanted = sql(`INSERT INTO titles (kind, title, year) SELECT 'movie', 'Ненайденный ' || n, 2020 FROM generate_series(1, 8) n RETURNING id`).split('\n')
  const gleb = add('Глеб', 'viewer', { requestsPerWeek: 2 })
  const asks = gleb.device()
  const answers = await Promise.all(wanted.slice(0, 6).map(titleId => asks('POST', '/api/requests', { titleId })))
  const over = answers.find(r => r.code === 'requests_limit')
  need(answers.filter(r => r.status === 200).length === 2 && answers.filter(r => r.code === 'requests_limit').length === 4, 'шесть заявок сразу при пределе две: прошли две', answers.map(r => r.text))
  need(Math.abs(Date.parse(over.json.error.until) - Date.now() - 7 * 864e5) < 6e4 && over.message, 'сказано, когда можно снова', over.text)
  const mine = answers.find(r => r.status === 200).json
  await asks('DELETE', `/api/requests/${mine.id}`)
  need((await asks('POST', '/api/requests', { titleId: wanted[6] })).status === 200 && (await asks('POST', '/api/requests', { titleId: wanted[7] })).code === 'requests_limit', 'отозванная до ответа заявка место возвращает')
  const eva = add('Ева', 'viewer', { autoApprove: true })
  const auto = await eva.device()('POST', '/api/requests', { titleId: wanted[0] })
  need(auto.json?.state === 'approved', 'заявка с автоодобрением принята сразу', auto.text)

  const enc = v => typeof v === 'number' ? Buffer.from(`i${v}e`) : typeof v === 'string' || Buffer.isBuffer(v) ? Buffer.concat([Buffer.from(`${Buffer.byteLength(v)}:`), Buffer.from(v)]) : Buffer.concat([Buffer.from('d'), ...Object.keys(v).sort().flatMap(k => [enc(k), enc(v[k])]), Buffer.from('e')])
  const torrent = (n, gb) => { const length = Math.round(gb * 2 ** 30); const piece = 1 << 24; return enc({ info: { name: `Demo Reel ${n} (2020).mkv`, length, 'piece length': piece, 'pieces': Buffer.alloc(Math.ceil(length / piece) * 20, n) } }).toString('base64') }
  const fedor = add('Фёдор', 'viewer,downloader', { downloadsGb: 5 })
  const loads = fedor.device()
  const took = await Promise.all([1, 2, 3, 4].map(n => loads('POST', '/api/downloads', { source: torrent(n, 2), libraryId: library.id, keep: true })))
  need(took.filter(r => r.status === 200).length === 2 && took.filter(r => r.code === 'downloads_limit').length === 2, 'четыре загрузки по 2 ГБ при пределе 5: прошли две', took.map(r => r.text))
  const look = await loads('POST', '/api/downloads', { source: torrent(9, 2), libraryId: library.id, keep: false })
  need(look.status === 200 && (await loads('POST', `/api/downloads/${look.json.id}/keep`)).code === 'downloads_limit', 'смотреть без сохранения можно, оставить себе — уже нет', look.text)
  const kept = took.find(r => r.status === 200).json
  await loads('DELETE', `/api/downloads/${kept.id}`)
  need((await loads('POST', `/api/downloads/${look.json.id}/keep`)).status === 204 && (await person(fedor.id)).downloads.count === 2, 'убранное недокачанным места не занимает')

  // ─── Администраторы ───
  const [a, b] = [add('Первый', 'admin'), add('Второй', 'admin')]
  const [as, bs] = [a.device(), b.device()]
  need((await as('PATCH', `/api/admin/users/${a.id}`, { blocked: true })).code === 'self' && (await as('PUT', `/api/admin/users/${a.id}/roles`, { roles: ['viewer'] })).code === 'self' && (await as('DELETE', `/api/admin/users/${a.id}`)).code === 'self', 'себя не заблокировать, не понизить и не удалить')
  const group = await as('POST', '/api/admin/users/bulk', { ids: [a.id, owner, gleb.id], patch: { blocked: true } })
  need(group.json.done === 2 && group.json.skipped.length === 1 && group.json.skipped[0].id === a.id && group.json.skipped[0].reason, 'в групповом действии себя пропускает и говорит почему', group.text)
  await as('PATCH', `/api/admin/users/${gleb.id}`, { blocked: false })
  let alive = true
  for (let i = 0; i < 8; i++) {
    const duel = await Promise.all([as('PATCH', `/api/admin/users/${b.id}`, i % 2 ? { roles: [] } : { blocked: true }), bs('PATCH', `/api/admin/users/${a.id}`, { blocked: true })])
    const left = Number(sql("SELECT count(*) FROM users WHERE 'admin' = ANY(roles) AND blocked_at IS NULL"))
    if (left !== 1 || duel.filter(r => r.status === 200).length !== 1) { alive = duel.map(r => r.text).join(' ') + left; break }
    sql(`UPDATE users SET roles = '{admin}', blocked_at = NULL WHERE id IN ('${a.id}', '${b.id}')`)
  }
  need(alive === true, 'двое администраторов разом закрывают друг друга: один всегда остаётся', alive)
  sql(`UPDATE users SET blocked_at = NULL WHERE id = '${owner}'; UPDATE users SET access_until = now() + interval '1 day' WHERE id IN ('${a.id}', '${b.id}')`)
  need((await as('PATCH', `/api/admin/users/${owner}`, { roles: ['viewer'] })).code === 'last_admin' && (await as('DELETE', `/api/admin/users/${owner}`)).code === 'last_admin' && (await as('POST', '/api/admin/users/bulk', { ids: [owner], patch: { blocked: true } })).json.skipped.length === 1, 'администратор со сроком не лишит сервер последнего постоянного')
  const boss = await enter({ sub: 'boss', name: 'Хозяйка', roles: ['admin'] })
  const bossId = (await boss.as('GET', '/api/me')).json.id
  need((await admin('PATCH', `/api/admin/users/${bossId}`, { blocked: true })).code === 'idp_admin' && (await admin('DELETE', `/api/admin/users/${bossId}`)).code === 'idp_admin', 'права от провайдера снимает только провайдер')
  need((await admin('PATCH', `/api/admin/users/${gleb.id}`, { limits: { height: 900 } })).json.error.field === 'limits.height' && (await admin('PATCH', `/api/admin/users/${gleb.id}`, { maxAge: 7 })).json.error.field === 'maxAge', 'ошибка говорит, у какого поля она')
  await edit(gleb.id, { presetId: own.id, note: 'Сосед снизу' })
  const neighbour = await person(gleb.id)
  need(neighbour.limits.streams === 2 && neighbour.limits.requestsPerWeek === null && neighbour.libraryIds.join() === library.id && neighbour.note === 'Сосед снизу', 'набор применяется целиком', neighbour)

  // ─── Личное ───
  sql(`INSERT INTO watch_log (id, user_id, title_id, platform, watched_ms, completed, started_at) VALUES (uuidv7(), '${vera.id}', '${tide.id}', 'web', 3600000, true, now() - interval '1 hour')`)
  sql(`INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms, watched, plays) VALUES ('${vera.id}', '${tide.id}', 0, 40000, true, 1) ON CONFLICT DO NOTHING; INSERT INTO user_titles (user_id, title_id, in_list, liked) VALUES ('${vera.id}', '${tide.id}', true, 1)`)
  await admin('DELETE', `/api/admin/playing/${await sessionOf(vera.id)}`)
  const closed = await person(vera.id)
  need(closed.history === null && closed.nowPlaying === null && !JSON.stringify(closed).includes('Slow Tide') && closed.stats.totalMs >= 3_600_000 && closed.stats.days.length === 30 && closed.watchedMs30 >= 3_600_000, 'историю администратор не видит, только часы', closed)
  const visible = await ok('GET', `/api/admin/users/${vera.id}/visible?q=tide`)
  need(visible.length === 1 && !visible[0].watched && !visible[0].inList && !visible[0].liked, '«глазами человека» чужих отметок не раскрывает', visible)
  const hers = ['/api/admin/users', '/api/admin/audit', '/api/admin/logs', '/api/admin/system', '/api/admin/overview', '/api/history', '/api/stats']
  const leaks = []
  for (const p of hers) { const t = (await admin('GET', p)).text; const i = t.indexOf('Slow Tide'); if (i >= 0 && t.slice(Math.max(0, i - 400), i + 400).includes('Вера')) leaks.push(p) }
  need(!leaks.length, 'ни один ответ не связывает человека с тем, что он смотрел', leaks.join())
  need((await veraTv('GET', '/api/me')).json.privacy.adminsSeeHistory === false, 'человек видит, что история закрыта')
  await ok('PATCH', '/api/admin/settings', { adminsSeeHistory: true })
  const opened = await person(vera.id)
  need(opened.history?.some(h => h.title === 'Slow Tide' && h.watchedMs === 3_600_000) && (await veraTv('GET', '/api/me')).json.privacy.adminsSeeHistory === true, 'включили — видно и администратору, и человеку, что видно', opened.history)
  await ok('PATCH', '/api/admin/settings', { adminsSeeHistory: false })
  const restricted = add('Дима')
  await edit(restricted.id, { libraryIds: [] })
  need((await ok('GET', `/api/admin/users/${restricted.id}/visible?q=quiet`)).length === 0, '«глазами человека»: закрытого не видно')
  const sorted = (await ok('GET', '/api/admin/users?sort=watched')).items
  need(sorted[0].id === vera.id && (await ok('GET', `/api/admin/users?q=${encodeURIComponent('вера')}`)).items.length === 1 && (await ok('GET', '/api/admin/users?role=admin')).items.some(p => p.id === bossId) && (await ok('GET', '/api/admin/users')).counts.expired === 1, 'поиск, порядок и счёт людей')

  // ─── Журнал действий ───
  await ok('PATCH', '/api/admin/settings', { tmdbKey: 'tmdb-key-0123456789abcdef', cacheLimitGb: 21 })
  const source = await ok('POST', '/api/admin/indexers', { name: 'Demo Feed', kind: 'torznab', url: 'https://feeds.example/api?t=search&q={query}&apikey=source-key-0123456789', apiKey: 'source-key-0123456789' })
  await ok('PATCH', `/api/admin/indexers/${source.id}`, { priority: 10 })
  await ok('PATCH', `/api/admin/libraries/${library.id}`, { name: 'Фильмы' })
  const audit = (await admin('GET', '/api/admin/audit')).json
  const act = kind => audit.items.find(i => i.kind === kind)
  need(['invite.used', 'invite.remove', 'preset.add', 'person.block', 'person.unblock', 'person.edit', 'person.sessions', 'playing.stop', 'playing.message', 'library.edit', 'source.add', 'source.edit', 'settings.edit'].every(k => sql(`SELECT count(*) FROM audit WHERE kind = '${k}'`) > 0), 'действия записаны', audit.items.map(i => i.kind).join())
  need(act('settings.edit').changes.some(c => c.field === 'cacheLimitGb' && c.from === 20 && c.to === 21) && act('settings.edit').changes.some(c => c.field === 'tmdbKey' && c.to === 'изменён' && c.from === null), 'видно, что на что поменяли; о ключе — только «изменён»', act('settings.edit'))
  need(act('library.edit').text === 'Изменена медиатека «Кино»' && act('library.edit').by.id === owner && act('source.edit').changes.length === 1, 'слова понятные, лишнего нет', [act('library.edit'), act('source.edit')])
  need((await admin('GET', '/api/admin/audit?kind=library', undefined, { 'accept-language': 'en' })).json.items[0].text === 'Library “Кино” changed' && (await ok('GET', '/api/admin/audit?kind=person')).items.every(i => i.kind.startsWith('person.')) && (await ok('GET', `/api/admin/audit?user=${gleb.id}`)).items.length > 0, 'язык и отборы')
  const older = await ok('GET', `/api/admin/audit?before=${audit.items[4].id}`)
  need(older.items[0]?.id === audit.items[5].id, 'листается назад')

  // ─── Ключи API ───
  const key = async (name, scopes) => { const k = await ok('POST', '/api/admin/keys', { name, scopes }); secrets.push(k.key); return Object.assign(asker({ authorization: `Bearer ${k.key}` }), { id: k.id, key: k.key }) }
  const [reader, shelf, chief] = [await key('Табло', ['read']), await key('Полка', ['library']), await key('Бот', ['admin'])]
  const keys = await admin('GET', '/api/admin/keys')
  need(keys.json.length === 3 && !secrets.some(s => keys.text.includes(s)) && !sql('SELECT row_to_json(k) FROM api_keys k').includes(reader.key), 'ключ показан один раз, в базе — хеш')
  need((await reader('GET', '/api/titles')).status === 200 && (await reader('GET', '/api/admin/overview')).status === 200 && (await reader('POST', `/api/admin/libraries/${library.id}/scan`)).status === 403 && (await shelf('POST', `/api/admin/libraries/${library.id}/scan`)).status === 202 && (await shelf('GET', '/api/admin/users')).status === 403 && (await chief('GET', '/api/admin/users')).status === 200, 'области действия: чтение, медиатеки, управление')
  // Каждый маршрут из исходников: чего нет в списке открытых, то закрыто. В проверках бывают и чужие: поддельный Хаб
  const src = readdirSync(join(root, 'crates/server/src'), { recursive: true }).filter(f => f.endsWith('.rs') && !f.endsWith('tests.rs')).map(f => readFileSync(join(root, 'crates/server/src', f), 'utf8')).join('\n')
  const paths = [...new Set([...src.matchAll(/\.route\(\s*"(\/api\/[^"]+)"/g)].map(m => m[1]))].filter(p => !p.includes('*'))
  const letters = { G: 'GET', P: 'POST', E: 'PATCH', U: 'PUT', D: 'DELETE' }
  const open = new Map([...src.matchAll(/\((\w), "(\/api\/[^"]+)", Scope::(\w+)\)/g)].map(m => [`${letters[m[1]]} ${m[2]}`, m[3]]))
  // Программу домашнего агента качают командой, приложения — с открытой страницы: файлы доступны без входа
  const free = /^\/api\/(health|auth\/|invites\/|agent\/files\/|apps(\/|$))/
  // Видео и звук отдаются по неугадываемому адресу: входа там не спрашивают ни у кого
  const byAddress = /^\/api\/(playback\/\{id\}|stickers\/\{id\}\/clip)\//
  const holes = []
  let tried = 0
  for (const path of paths.filter(p => !free.test(p) && !byAddress.test(p))) {
    for (const method of Object.values(letters)) {
      if (open.get(`${method} ${path}`) === 'Read') continue
      const r = await reader(method, path.replace('{key}', 'nothing').replace('{rendition}', 'v').replace(/\{\w+\}/g, '00000000-0000-0000-0000-000000000001'), method === 'GET' ? undefined : {})
      tried++
      // Домашнему агенту и DalyHub ключ — вообще не вход
      if (![403, 405].includes(r.status) && !(r.status === 401 && /^\/api\/(agent|hub)\//.test(path))) holes.push(`${method} ${path} ${r.status}`)
    }
  }
  need(tried > 200 && !holes.length, `ключ «только чтение» не пускают больше никуда (${tried} запросов)`, holes.join('\n    '))
  const taken = [...open.keys()].filter(k => !paths.includes(k.split(' ')[1]))
  need(!taken.length, 'в списке открытых маршрутов нет несуществующих', taken.join())
  need((await chief('PUT', `/api/admin/users/${gleb.id}/roles`, { roles: ['admin'] })).status === 403 && (await chief('POST', '/api/admin/keys', { name: 'Ещё', scopes: ['admin'] })).status === 403 && (await chief('GET', '/api/admin/backup/file')).status === 403 && (await chief('GET', '/api/me')).status === 403 && (await play(chief)).status === 403, 'и ключ управления не выдаёт администраторов, ключей, копии и чужого «я»')
  need((await asker({ cookie: `${rootCookie.split('=')[0]}=${reader.key}` })('GET', '/api/titles')).status === 401, 'ключ в cookie не работает')
  await chief('PATCH', `/api/admin/users/${gleb.id}`, { note: 'От бота' })
  need((await ok('GET', '/api/admin/audit?kind=person.edit')).items[0].text.includes('ключ «Бот»') && (await ok('GET', '/api/admin/keys')).find(k => k.name === 'Бот').lastUsedAt, 'видно, что действовал ключ')
  await ok('DELETE', `/api/admin/keys/${reader.id}`)
  need((await reader('GET', '/api/titles')).status === 401, 'удалённый ключ не действует')
  const his = await (async () => { sql(`UPDATE users SET access_until = NULL WHERE id = '${a.id}'`); const k = (await as('POST', '/api/admin/keys', { name: 'Первого', scopes: ['admin'] })).json; secrets.push(k.key); return asker({ authorization: `Bearer ${k.key}` }) })()
  need((await his('GET', '/api/admin/users')).status === 200 && (await edit(a.id, { roles: ['viewer'] })) && (await his('GET', '/api/admin/users')).status === 401, 'создатель больше не администратор — ключ не действует')

  // ─── Расписание, поиск, обзор ───
  const plan = await ok('GET', '/api/admin/schedule')
  need(plan.length >= 5 && plan.every(t => t.name && t.note && t.everyMs > 0) && plan.find(t => t.key === 'scan').lastAt && Date.parse(plan.find(t => t.key === 'backup').nextAt) > Date.now(), 'расписание: что было и что будет', plan)
  const before = plan.find(t => t.key === 'cleanup').lastAt
  need((await admin('POST', '/api/admin/schedule/cleanup/run')).status === 202 && await until(async () => { const t = (await ok('GET', '/api/admin/schedule')).find(t => t.key === 'cleanup'); return !t.running && t.lastAt > before && t.lastError === null }, 5000, 'уборка прошла') && (await admin('POST', '/api/admin/schedule/nothing/run')).status === 404, 'дело выполняется по просьбе')
  const found = await ok('GET', '/api/admin/search?q=e')
  need(['title', 'source'].every(k => found.some(f => f.kind === k)) && [...found, ...plan, ...empty.attention].every(x => x.icon === null) && plan.every(t => t.pluginId === null) && (await ok('GET', `/api/admin/search?q=${encodeURIComponent('Вера')}`))[0].link === `/admin/people/${vera.id}` && (await ok('GET', '/api/admin/search?q=')).length === 0, 'поиск по управлению', found)
  const times = []
  for (let i = 0; i < 10; i++) { const t = performance.now(); await ok('GET', '/api/admin/overview'); times.push(performance.now() - t) }
  times.sort((x, y) => x - y)
  need(times[5] < 60, `обзор отвечает быстро: ${times[5].toFixed(0)} мс`)
  need((await ok('GET', '/api/admin/overview')).setup === null, 'обязательные шаги сделаны — первых шагов больше нет')

  // ─── Перенос настроек ───
  const file = await admin('GET', '/api/admin/settings/export')
  need(!secrets.some(s => file.text.includes(s)) && file.json.sources[0].needs.includes('apiKey') && file.json.sources[0].needs.includes('url') && file.json.presets.find(p => p.name === 'Соседи').libraries.join() === 'Фильмы', 'выгрузка без секретов, медиатеки по названиям', file.text)
  const importing = (body, dry) => admin('POST', `/api/admin/settings/import${dry ? '?dry=true' : ''}`, body)
  const nothing = await importing(file.json, true)
  need(nothing.json?.changes.length && nothing.json.changes.every(c => c.action === 'skip'), 'свой же файл ничего не меняет', nothing.text)
  const next = structuredClone(file.json)
  next.settings.serverName = 'Кинозал'
  next.settings.tmdbKey = 'чужой'
  next.presets.push({ name: 'Дача', roles: ['viewer'], libraries: ['Фильмы', 'Мультфильмы'], maxAge: null, limits: { streams: 3 } })
  next.sources.push({ ...next.sources[0], name: 'Demo Feed 2' })
  next.sources[0].priority = 20
  const dry = (await importing(next, true)).json
  const line = (kind, name) => dry.changes.find(c => c.kind === kind && c.name === name)
  need(line('settings', 'serverName')?.action === 'change' && line('preset', 'Дача')?.action === 'add' && line('preset', 'Дача').text.includes('Мультфильмы') && line('source', 'Demo Feed')?.text === 'priority: 10 → 20' && line('source', 'Demo Feed 2')?.text.includes('ключ') && !line('settings', 'tmdbKey'), 'сначала сказано, что изменится', dry)
  need((await ok('GET', '/api/admin/settings')).serverName === 'DalyCinema' && (await ok('GET', '/api/admin/presets')).length === 5, 'проверка ничего не меняет')
  const broken = structuredClone(next)
  broken.presets.at(-1).roles = ['admin']
  need((await importing(broken)).json.error?.field === 'presets' && (await ok('GET', '/api/admin/settings')).serverName === 'DalyCinema', 'файл с ошибкой не применяется даже частью')
  need((await importing(next)).status === 200 && (await ok('GET', '/api/admin/settings')).serverName === 'Кинозал' && (await importing(next, true)).json.changes.every(c => c.action === 'skip'), 'загрузка применяется, повторная — уже без изменений')
  const [old, fresh] = ['Demo Feed', 'Demo Feed 2'].map(n => sql(`SELECT enabled || ' ' || (api_key IS NOT NULL) || ' ' || (url LIKE '%source-key%') FROM indexers WHERE name = '${n}'`))
  need(old === 'true true true' && fresh === 'false false false', 'у здешнего источника секреты целы, новый без ключа выключен', [old, fresh])

  // ─── Журнал сервера ───
  const log = await ok('GET', '/api/admin/logs?level=debug')
  // Нули в конце долей секунды сервер не пишет, а сравниваем строки
  const micro = l => l.at.replace(/(\.\d+)?Z$/, (_, f = '.') => f.padEnd(7, '0'))
  need(log.items.length > 0 && log.items.every((l, i, all) => !i || micro(l) < micro(all[i - 1])) && (await ok('GET', `/api/admin/logs?after=${encodeURIComponent(log.items[1].at)}`)).items.some(l => l.at === log.items[0].at), 'журнал сервера: свежие сверху, новое — по after', log.items.slice(0, 2))
  need(log.next === null || (await ok('GET', `/api/admin/logs?before=${encodeURIComponent(log.next)}`)).items.every(l => micro(l) < micro({ at: log.next })), 'листается назад')
  need((await admin('GET', '/api/admin/logs?level=громко')).status === 400, 'неизвестный уровень — отказ')

  // ─── Чужим сюда нельзя ───
  const outside = []
  for (const p of paths.filter(p => p.startsWith('/api/admin/'))) for (const m of Object.values(letters)) {
    const at = p.replace(/\{\w+\}/g, '00000000-0000-0000-0000-000000000001')
    for (const [who, want] of [[anyone, 401], [veraTv, 403]]) { const r = await who(m, at, m === 'GET' ? undefined : {}); if (r.status !== want && r.status !== 405 && !(r.status === 200 && /profiles$/.test(p))) outside.push(`${m} ${p} ${r.status}`) }
  }
  need(!outside.length, 'зрителю и без входа управление закрыто целиком', outside.join('\n    '))

  // ─── Резервная копия ───
  need((await ok('GET', '/api/admin/backup')).state === 'none' && (await admin('GET', '/api/admin/backup/file')).status === 404, 'копии ещё нет')
  // Копию сравним с базой: пусть описания сперва дособерутся
  await until(() => sql("SELECT count(*) FROM jobs WHERE state IN ('queued', 'running')") === '0', 30_000, 'очередь опустела')
  need((await admin('POST', '/api/admin/backup')).status === 202, 'копия заказана')
  const ready = await until(async () => { const b = await ok('GET', '/api/admin/backup'); return b.state !== 'running' && b }, 20_000, 'копия готова')
  const copy = await admin('GET', '/api/admin/backup/file')
  need(ready.state === 'ok' && copy.bytes.length === ready.sizeBytes && copy.headers.get('content-disposition').includes('.dcbackup'), 'копия скачивается', ready)
  const stored = join(data, 'backups', readdirSync(join(data, 'backups'))[0])
  need((statSync(stored).mode & 0o777) === 0o600 && !['Вера', 'Slow Tide', 'mira@example.com', ...secrets].some(s => copy.bytes.includes(s)), 'в файле нет ни людей, ни просмотров, ни ключей открытым текстом')
  need((await ok('GET', '/api/admin/audit?kind=backup')).items.some(i => i.kind === 'backup.download'), 'скачивание записано в журнал')
  // Запись о самом запуске копии ложится в журнал рядом со снимком и может в него не попасть
  const counts = db => sql("SELECT (SELECT count(*) FROM users) || ' ' || (SELECT sum(watched_ms) FROM watch_log) || ' ' || (SELECT count(*) FROM files) || ' ' || (SELECT count(*) FROM tracks) || ' ' || (SELECT count(*) FROM presets) || ' ' || (SELECT count(*) FROM audit WHERE kind NOT IN ('backup.download', 'backup.run')) || ' ' || (SELECT md5(string_agg(u::text, '' ORDER BY id)) FROM users u) || ' ' || (SELECT md5(string_agg(t::text, '' ORDER BY id)) FROM titles t) || ' ' || (SELECT md5(data::text) FROM server_settings)", db)
  const want = counts(DB)
  await stop(server)
  const stray = restore(DB, stored, randomBytes(32).toString('hex'), '--replace')
  need(stray.status !== 0 && /DALYCINEMA_SECRET_KEY/.test(stray.stderr) && counts(DB) === want, 'чужим ключом не открывается, база цела', stray.stderr)
  need(restore(DB, stored, secretKey).status !== 0, 'непустую базу без --replace не трогает')
  const torn = join(tmp, 'torn.dcbackup')
  writeFileSync(torn, copy.bytes.subarray(0, copy.bytes.length - 40))
  need(restore(DB, torn, secretKey, '--replace').status !== 0 && counts(DB) === want, 'обрезанный файл не восстанавливается, база цела')
  const back = restore(`${DB}_2`, stored, secretKey)
  need(back.status === 0 && counts(`${DB}_2`) === want, 'на новой базе всё то же: люди, просмотры, каталог, настройки', back.stderr + back.stdout)
  need(restore(`${DB}_2`, stored, secretKey, '--replace').status === 0 && counts(`${DB}_2`) === want, 'и поверх непустой')
  server = await start(`${DB}_2`)
  const login = await anyone('POST', '/api/auth/password', { password })
  const there = asker({ cookie: login.headers.getSetCookie().map(c => c.split(';')[0]).join('; ') })
  need((await there('GET', '/api/admin/settings')).json.tmdbConfigured && (await there('GET', '/api/admin/indexers')).json.some(i => i.hasKey) && (await play(there)).status === 200, 'восстановленный сервер работает, секреты открываются')
  need((await veraTv('GET', '/api/me')).status === 401, 'прежние входы не переносятся')

  // ─── Секреты в журналах ───
  await stop(server)
  const spilled = secrets.filter(s => output.includes(s))
  need(!spilled.length && output.length > 10_000, 'в выводе сервера нет ни кодов, ни ключей, ни токенов', spilled.map(s => output.slice(output.indexOf(s) - 200, output.indexOf(s)).replaceAll(s, '•')).join('\n'))
} catch (e) { need(false, e.message, e.stack) } finally {
  await stop(server)
  if (failed.length) { writeFileSync(join(tmpdir(), 'dalycinema-people.log'), output); console.log(`Вывод сервера — ${join(tmpdir(), 'dalycinema-people.log')}`) }
  for (const db of [DB, `${DB}_2`]) sql(`DROP DATABASE IF EXISTS ${db}`, 'postgres')
  if (existsSync(tmp)) rmSync(tmp, { recursive: true, force: true })
  idp.close(); idp.closeAllConnections()
}
console.log(failed.length ? `Не прошло: ${failed.length} из ${passed + failed.length}` : `Прошло всё: ${passed}`)
process.exit(failed.length ? 1 : 0)

function randomUuid() { return '00000000-0000-4000-8000-000000000001' }
