#!/usr/bin/env node
// Вход через OpenID Connect на поддельном провайдере: PKCE, nonce, роли, чужие и испорченные ответы.
// Запускает свой экземпляр сервера на :8599 с отдельной базой dalycinema_check; рабочая база не трогается.
//   cargo build -p dalycinema-server && node tools/check-oidc.mjs
import { execFileSync, spawn } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const sql = (q, db = 'postgres') => execFileSync('docker', ['exec', 'dalycinema-dev-postgres-1', 'psql', '-U', 'dalycinema', '-d', db, '-Atc', q]).toString().trim()
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-oidc-'))
const base = 'http://localhost:8599'
let failed = 0
const need = (ok, what) => { console.log(ok ? '✓' : '✗', what); if (!ok) failed++ }

const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const { privateKey: strangerKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const b64 = v => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url')
const codes = new Map()
let person = {}
let spoil = {}
let issuer = ''
const idp = http.createServer((q, r) => {
  const u = new URL(q.url, issuer)
  const json = (v, s = 200) => r.writeHead(s, { 'content-type': 'application/json' }).end(JSON.stringify(v))
  if (u.pathname === '/.well-known/openid-configuration') return json({ issuer, authorization_endpoint: `${issuer}/authorize`, token_endpoint: `${issuer}/token`, userinfo_endpoint: `${issuer}/userinfo`, jwks_uri: `${issuer}/jwks`, response_types_supported: ['code'], id_token_signing_alg_values_supported: ['RS256'], token_endpoint_auth_methods_supported: ['client_secret_post', 'client_secret_basic'], code_challenge_methods_supported: ['S256'] })
  if (u.pathname === '/jwks') return json({ keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'k1', use: 'sig', alg: 'RS256' }] })
  if (u.pathname === '/userinfo') return json(person)
  let body = ''
  q.on('data', d => { body += d }).on('end', () => {
    const f = new URLSearchParams(body)
    const asked = codes.get(f.get('code'))
    codes.delete(f.get('code'))
    const secret = f.get('client_secret') ?? Buffer.from((q.headers.authorization ?? '').slice(6), 'base64').toString().split(':')[1]
    if (!asked || secret !== 'test-secret' || createHash('sha256').update(f.get('code_verifier') ?? '').digest('base64url') !== asked.challenge || f.get('redirect_uri') !== asked.redirect) return json({ error: 'invalid_grant' }, 400)
    const now = Math.floor(Date.now() / 1000)
    const head = `${b64({ alg: 'RS256', kid: 'k1', typ: 'JWT' })}.${b64({ iss: issuer, aud: 'dalycinema', iat: now, exp: now + 300, nonce: asked.nonce, ...person, ...spoil.claims })}`
    json({ access_token: 'a', token_type: 'Bearer', id_token: `${head}.${sign('sha256', Buffer.from(head), spoil.key ?? privateKey).toString('base64url')}` })
  })
}).listen(0, '127.0.0.1')
await new Promise(r => idp.once('listening', r))
issuer = `http://127.0.0.1:${idp.address().port}`

/** Проходит вход как браузер. Возвращает cookie и адрес, куда привели */
async function login(who, bad = {}) {
  person = who
  spoil = bad
  const a = await fetch(`${base}/api/auth/oidc/login?next=${encodeURIComponent(bad.next ?? '/movies')}`, { redirect: 'manual' })
  const flow = a.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
  const to = new URL(a.headers.get('location'))
  const code = randomBytes(12).toString('hex')
  codes.set(code, { challenge: to.searchParams.get('code_challenge'), nonce: to.searchParams.get('nonce'), redirect: to.searchParams.get('redirect_uri') })
  const b = await fetch(`${base}/api/auth/oidc/callback?code=${code}&state=${bad.state ?? to.searchParams.get('state')}`, { redirect: 'manual', headers: { cookie: bad.noCookie ? '' : flow } })
  const cookie = b.headers.getSetCookie().map(c => c.split(';')[0]).filter(c => !c.endsWith('=')).join('; ')
  return { cookie, to: b.headers.get('location'), ask: to }
}
const get = async (cookie, path) => { const r = await fetch(base + path, { headers: { cookie } }); return { status: r.status, json: await r.json().catch(() => null) } }

sql('DROP DATABASE IF EXISTS dalycinema_check')
sql('CREATE DATABASE dalycinema_check')
const server = spawn(join(root, 'target/debug/dalycinema'), { cwd: tmp, stdio: ['ignore', 'ignore', 'inherit'], env: { PATH: process.env.PATH, HOME: process.env.HOME, RUST_LOG: 'error', DALYCINEMA_DATABASE_URL: 'postgres://dalycinema:dalycinema@localhost:5500/dalycinema_check', DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: '127.0.0.1:8599', DALYCINEMA_DATA_DIR: tmp, DALYCINEMA_MEDIA_ROOTS: tmp, DALYCINEMA_OIDC_ISSUER: issuer, DALYCINEMA_OIDC_CLIENT_ID: 'dalycinema', DALYCINEMA_OIDC_CLIENT_SECRET: 'test-secret' } })
try {
  for (let i = 0; i < 60; i++) { if (await fetch(`${base}/api/health`).then(r => r.ok, () => false)) break; await new Promise(r => setTimeout(r, 200)) }
  const mira = { sub: 'u1', name: 'Мира', email: 'mira@example.com', email_verified: true }
  const first = await login(mira)
  need(first.ask.searchParams.get('code_challenge_method') === 'S256' && first.ask.searchParams.get('nonce'), 'запрос с PKCE и nonce')
  need(first.to === '/movies', 'возврат туда, откуда пришли')
  const me = await get(first.cookie, '/api/me')
  need(me.status === 200 && me.json.name === 'Мира' && me.json.roles.length === 0, 'новый человек вошёл без ролей')
  need((await get(first.cookie, '/api/titles')).status === 403, 'без роли каталог закрыт')
  const boss = await login({ ...mira, roles: ['admin'] })
  const bossMe = await get(boss.cookie, '/api/me')
  need(bossMe.json.id === me.json.id && bossMe.json.roles.includes('admin'), 'админ daly.rest — админ здесь')
  sql(`UPDATE users SET roles = array_append(roles, 'viewer') WHERE id = '${me.json.id}' AND NOT 'viewer' = ANY(roles)`, 'dalycinema_check')
  const back = await get((await login(mira)).cookie, '/api/me')
  need(!back.json.roles.includes('admin') && back.json.roles.includes('viewer'), 'роль у провайдера сняли — снялась и здесь, выданное вручную осталось')
  const viewer = (await login(mira)).cookie
  need((await get(viewer, '/api/titles')).status === 200, 'зрителю каталог открыт')
  const closed = []
  for (const path of ['/api/admin/libraries', '/api/admin/fs', '/api/admin/files', '/api/admin/settings', '/api/admin/users', '/api/admin/system', '/api/admin/jobs', '/api/admin/indexers', '/api/admin/studios', '/api/admin/metadata/search?q=a', '/api/downloads', '/api/releases?q=a']) if ((await get(viewer, path)).status !== 403) closed.push(path)
  const write = async (method, path, body) => (await fetch(base + path, { method, headers: { 'cookie': viewer, 'origin': base, 'content-type': 'application/json' }, body: JSON.stringify(body) })).status
  const id = '00000000-0000-0000-0000-000000000001'
  for (const [m, path, body] of [['POST', '/api/admin/libraries', { name: 'x', kind: 'movies', path: tmp }], ['PUT', `/api/admin/users/${id}/roles`, { roles: ['admin'] }], ['PATCH', '/api/admin/settings', {}], ['DELETE', `/api/admin/titles/${id}`, {}], ['PUT', `/api/versions/${id}/markers`, { markers: [] }], ['PUT', `/api/versions/${id}/audio-offset`, { audioTrackId: id, offsetMs: 1 }], ['POST', '/api/downloads', { source: 'x', libraryId: id }], ['POST', '/api/downloads/inspect', { source: 'x' }]]) if ((await write(m, path, body)) !== 403) closed.push(`${m} ${path}`)
  need(closed.length === 0, `зрителю закрыты управление и загрузки ${closed.join(', ')}`)
  sql(`UPDATE users SET roles = array_append(roles, 'admin') WHERE id = '${me.json.id}'`, 'dalycinema_check')
  need((await get((await login(mira)).cookie, '/api/me')).json.roles.includes('admin'), 'админ, назначенный вручную, остаётся админом')
  need((await get((await login({ sub: 'u2', name: 'Чужой', email: 'mira@example.com', email_verified: true })).cookie, '/api/me')).json.id !== me.json.id, 'чужой sub с той же почтой не забирает аккаунт')
  for (const [what, who, bad] of [
    ['чужая подпись', mira, { key: strangerKey }], ['чужой nonce', mira, { claims: { nonce: 'x' } }], ['токен для другого приложения', mira, { claims: { aud: 'other' } }],
    ['чужой издатель', mira, { claims: { iss: 'https://evil.example' } }], ['просроченный токен', mira, { claims: { exp: 1000 } }], ['подменённый state', mira, { state: 'x' }], ['без cookie входа', mira, { noCookie: true }],
  ]) {
    const r = await login(who, bad)
    need(r.to?.startsWith('/login?error=') && (await get(r.cookie, '/api/me')).status === 401, `отказ: ${what}`)
  }
  for (const next of ['https://evil.example', '//evil.example', '/\\evil.example']) need(new URL((await login(mira, { next })).to, base).origin === base, `не уводит на ${next}`)
} finally {
  server.kill()
  await new Promise(r => server.once('exit', r))
  sql('DROP DATABASE IF EXISTS dalycinema_check')
  rmSync(tmp, { recursive: true, force: true })
  idp.close(); idp.closeAllConnections()
}
process.exit(failed ? 1 : 0)
