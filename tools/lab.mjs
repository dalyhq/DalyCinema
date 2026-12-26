// Общее для проверок раздач: живой сервер из .env, свой раздающий и свой трекер на 127.0.0.1.
import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import http from 'node:http'
import net from 'node:net'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
export const env = Object.fromEntries(readFileSync(join(root, '.env'), 'utf8').split('\n').filter(l => /^[A-Z_]+=/.test(l)).map(l => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1).trim()]))
export const need = (ok, what) => { if (!ok) throw new Error(what); console.log('✓', what) }
export const sleep = ms => new Promise(r => setTimeout(r, ms))
export async function until(check, ms, what) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(500)) { const v = await check(); if (v) return v }
  throw new Error(`не дождались: ${what}`)
}

export const enc = v => typeof v === 'number' ? Buffer.from(`i${v}e`)
  : typeof v === 'string' || Buffer.isBuffer(v) ? Buffer.concat([Buffer.from(`${Buffer.byteLength(v)}:`), Buffer.from(v)])
    : Array.isArray(v) ? Buffer.concat([Buffer.from('l'), ...v.map(enc), Buffer.from('e')])
      : Buffer.concat([Buffer.from('d'), ...Object.keys(v).sort().flatMap(k => [enc(k), enc(v[k])]), Buffer.from('e')])
const msg = (id, ...body) => { const b = Buffer.concat(body); const h = Buffer.alloc(5); h.writeUInt32BE(b.length + 1); h[4] = id; return Buffer.concat([h, b]) }

/** Раздача из файлов `[{ path, data }]`: `torrent()` — её описание. bps — скорость раздающего, 0 — без предела. */
export async function seed(name, files, { piece = 1 << 16, bps = 0 } = {}) {
  const data = Buffer.concat(files.map(f => f.data))
  const pieces = Array.from({ length: Math.ceil(data.length / piece) }, (_, i) => data.subarray(i * piece, (i + 1) * piece))
  const list = files.length === 1 ? { length: data.length } : { files: files.map(f => ({ length: f.data.length, path: f.path.split('/') })) }
  const info = { ...list, name, 'piece length': piece, 'pieces': Buffer.concat(pieces.map(p => createHash('sha1').update(p).digest())) }
  const hash = createHash('sha1').update(enc(info)).digest()
  const sent = { bytes: 0 }
  let free = 0
  // Рукопожатие, «всё есть», «качай», ответы на запросы кусков
  const seeder = net.createServer(s => {
    let buf = Buffer.alloc(0)
    let greeted = false
    s.on('error', () => {})
    s.on('data', d => {
      buf = Buffer.concat([buf, d])
      if (!greeted) {
        if (buf.length < 68) return
        buf = buf.subarray(68)
        greeted = true
        const bits = Buffer.alloc(Math.ceil(pieces.length / 8))
        pieces.forEach((_, i) => { bits[i >> 3] |= 0x80 >> (i & 7) })
        s.write(Buffer.concat([Buffer.from([19]), Buffer.from('BitTorrent protocol'), Buffer.alloc(8), hash, Buffer.from('-DC0001-'), randomBytes(12), msg(5, bits), msg(1)]))
      }
      while (buf.length >= 4 && buf.length >= 4 + buf.readUInt32BE(0)) {
        const m = buf.subarray(4, 4 + buf.readUInt32BE(0))
        buf = buf.subarray(4 + m.length)
        if (m[0] !== 6) continue
        const [i, from, len] = [m.readUInt32BE(1), m.readUInt32BE(5), m.readUInt32BE(9)]
        const send = () => { sent.bytes += len; if (!s.destroyed) s.write(msg(7, m.subarray(1, 9), pieces[i].subarray(from, from + len))) }
        if (!bps) { send(); continue }
        free = Math.max(free, Date.now()) + len * 1000 / bps
        setTimeout(send, free - Date.now())
      }
    })
  }).listen(0, '127.0.0.1')
  const tracker = http.createServer((_, r) => {
    const p = Buffer.alloc(6)
    p.set([127, 0, 0, 1])
    p.writeUInt16BE(seeder.address().port, 4)
    r.end(enc({ interval: 60, peers: p }))
  }).listen(0, '127.0.0.1')
  await Promise.all([seeder, tracker].map(x => new Promise(r => x.once('listening', r))))
  return {
    size: data.length, sent, hash: hash.toString('hex'),
    torrent: () => enc({ announce: `http://127.0.0.1:${tracker.address().port}/announce`, info }),
    close() { tracker.close(); tracker.closeAllConnections(); seeder.close() },
  }
}

/** Запрос прямо в базу: завести то, чего через API не заведёшь. */
export const sql = (text, vars = {}) => {
  const db = new URL(env.DALYCINEMA_DATABASE_URL)
  return execFileSync('psql', ['-XqAt', '-v', 'ON_ERROR_STOP=1', ...Object.entries(vars).flatMap(([k, v]) => ['-v', `${k}=${v}`])],
    { input: text, env: { ...process.env, PGHOST: db.hostname, PGPORT: db.port || '5432', PGUSER: db.username, PGPASSWORD: decodeURIComponent(db.password), PGDATABASE: db.pathname.slice(1) } }).toString().trim()
}

/** Новый человек с ролями и запросы от его имени. */
export const people = (base, undo) => (name, roles) => {
  const token = randomBytes(32).toString('base64url')
  const id = sql(`INSERT INTO users (name, roles) VALUES (:'name', :'roles') RETURNING id;`, { name, roles: `{${roles}}` })
  undo.unshift(async () => { sql(`DELETE FROM users WHERE id = :'id';`, { id }) })
  sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode(:'hash', 'hex'), :'id', 'Проверка', 'web', now() + interval '10 minutes');`,
    { id, hash: createHash('sha256').update(token).digest('hex') })
  const as = async (method, path, body, headers = {}) => {
    const r = await fetch(base + path, { method, headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json', ...headers }, body: body === undefined ? undefined : typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body) })
    const text = await r.text()
    let json = null
    try { json = JSON.parse(text) } catch { /* не JSON */ }
    return { status: r.status, text, json }
  }
  return Object.assign(as, { id, token })
}

/** Вход администратором и запросы к серверу. */
export async function client(base) {
  let cookie = ''
  const api = async (method, path, body) => {
    const res = await fetch(base + path, { method, headers: { cookie, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
    if (path.endsWith('/password')) cookie = res.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
    const text = await res.text()
    if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${text}`)
    return { json: text ? JSON.parse(text) : null, text }
  }
  await api('POST', '/api/auth/password', { password: env.DALYCINEMA_ADMIN_PASSWORD })
  return api
}
