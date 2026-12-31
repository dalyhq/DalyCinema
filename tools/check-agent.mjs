#!/usr/bin/env node
// Домашний агент на живом сервере, без интернета: настоящий агент, свои сайты на 127.0.0.1, плагин-марионетка, а ещё
// «злой» сервер, которому не должен верить агент, и «злой» агент, которому не должен верить сервер. Созданное убирается.
// Нужны psql, cargo, собранный dalycinema-agent и настройка сервера DALYCINEMA_PLUGINS_HOME=true. Прежний токен агента
// проверка заменяет, поэтому на рабочем сервере её не запускают.
//   node tools/check-agent.mjs [http://localhost:8500] [target/debug/dalycinema-agent]
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import http from 'node:http'
import { connect } from 'node:net'
import { hostname, tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, people, root, seed, sleep, sql } from './lab.mjs'
import { ownAgents } from './own-agents.mjs'
import { puppet, stage } from './puppet.mjs'

const [base = 'http://localhost:8500', bin = join(root, 'target/debug/dalycinema-agent')] = process.argv.slice(2)
const tag = randomBytes(3).toString('hex')
const word = () => randomBytes(9).toString('hex')
const [PASSWORD, KEY, PARAM] = [`п@роль ${word()}`, `ключ-${word()}`, word()]
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const undo = []
const person = people(base, undo)
const sha = data => createHash('sha256').update(data).digest('hex')
const enc = encodeURIComponent
/** Чаще, чем `until`: здесь считаются доли секунды. */
async function when(check, ms, what) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(40)) { const v = await check(); if (v) return v }
  throw new Error(`не дождались: ${what}`)
}
async function timed(work) { const from = Date.now(); const got = await work(); return [got, Date.now() - from] }

// ─── WebSocket руками: так видно и то, чего приличная сторона не пришлёт ───
function ws(sock, masked, on) {
  let buf = Buffer.alloc(0)
  let parts = []
  let kind = 0
  sock.on('error', () => {})
  sock.on('data', (d) => {
    buf = Buffer.concat([buf, d])
    for (;;) {
      if (buf.length < 2) return
      let [at, n] = [2, buf[1] & 127]
      if (n === 126) { if (buf.length < 4) return; n = buf.readUInt16BE(2); at = 4 }
      else if (n === 127) { if (buf.length < 10) return; n = Number(buf.readBigUInt64BE(2)); at = 10 }
      const mask = buf[1] & 128 ? 4 : 0
      if (buf.length < at + mask + n) return
      const body = Buffer.from(buf.subarray(at + mask, at + mask + n))
      for (let i = 0; mask && i < n; i++) body[i] ^= buf[at + (i & 3)]
      const [op, last] = [buf[0] & 15, buf[0] & 128]
      buf = buf.subarray(at + mask + n)
      if (op >= 8) { if (op === 9) out.send(10, body); on(op, body); continue }
      if (op) kind = op
      parts.push(body)
      if (last) { on(kind, Buffer.concat(parts)); parts = [] }
    }
  })
  const out = {
    send(op, data) {
      const body = Buffer.from(data)
      const head = body.length < 126 ? Buffer.from([128 | op, body.length]) : Buffer.alloc(body.length < 65536 ? 4 : 10)
      if (body.length >= 126) {
        head[0] = 128 | op
        if (body.length < 65536) { head[1] = 126; head.writeUInt16BE(body.length, 2) } else { head[1] = 127; head.writeBigUInt64BE(BigInt(body.length), 2) }
      }
      const mask = masked ? randomBytes(4) : Buffer.alloc(0)
      if (masked) { head[1] |= 128; for (let i = 0; i < body.length; i++) body[i] ^= mask[i & 3] }
      if (!sock.destroyed) sock.write(Buffer.concat([head, mask, body]))
    },
    json(v) { this.send(1, JSON.stringify(v)) },
    end() { sock.destroy() },
  }
  return out
}
const part = (id, body) => { const n = Buffer.alloc(4); n.writeUInt32BE(id); return Buffer.concat([n, body]) }
/** Подключиться к серверу самим. Возвращает ответ, а если пустили — и связь. */
const dial = (token, on = () => {}) => new Promise((done) => {
  const u = new URL(base)
  const s = connect(u.port, '127.0.0.1')
  s.write(`GET /api/agent/live HTTP/1.1\r\nHost: ${u.host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: ${randomBytes(16).toString('base64')}\r\n${token ? `Authorization: Bearer ${token}\r\n` : ''}\r\n`)
  s.on('error', () => done({ status: 0 }))
  s.once('data', (d) => {
    const end = d.indexOf('\r\n\r\n')
    const status = Number(d.toString('latin1', 9, 12))
    if (status !== 101) { s.destroy(); return done({ status }) }
    const link = ws(s, true, on)
    if (d.length > end + 4) s.unshift(d.subarray(end + 4))
    done({ status, link })
  })
})
/** Притвориться сервером. `talk(связь)` возвращает, что делать с сообщениями агента, а ничего — оборвать. */
async function pose(talk) {
  const links = []
  const s = http.createServer().listen(0, '127.0.0.1')
  s.on('upgrade', (q, sock) => {
    let on
    const link = ws(sock, false, (op, body) => on?.(op, body))
    on = talk(link)
    if (!on) return sock.destroy()
    links.push(link)
    sock.write(`HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: ${createHash('sha1').update(`${q.headers['sec-websocket-key']}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest('base64')}\r\n\r\n`)
  })
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections(); links.forEach(l => l.end()) })
  return s.address().port
}
const hello = (more = {}) => ({ type: 'hello', protocol: 1, version: '0', name: 'чужой', os: 'test', homeNetwork: true, thisComputer: true, atOnce: 8, spare: false, ...more })

// ─── Агент ───
const said = []
function agent(config, wrap = []) {
  const [cmd, ...args] = [...wrap, bin, 'run', '--stdio']
  const child = spawn(cmd, args, { env: { PATH: process.env.PATH, HOME: join(tmp, 'home') }, cwd: tmp })
  const lines = []
  let rest = ''
  child.stdout.on('data', (d) => {
    said.push(String(d))
    rest += d
    for (let at; (at = rest.indexOf('\n')) >= 0; rest = rest.slice(at + 1)) lines.push(JSON.parse(rest.slice(0, at)))
  })
  child.stderr.on('data', (d) => { said.push(String(d)); lines.push({ type: 'stderr', text: String(d) }) })
  child.stdin.on('error', () => {})
  child.stdin.write(`${JSON.stringify(config)}\n`)
  const states = () => lines.filter(l => l.type === 'state')
  const me = {
    child, lines, states, code: undefined,
    /** Дождаться состояния; `after` — сколько состояний уже было. */
    on: (state, reason = null, ms = 6000, after = 0) => when(() => states().slice(after).find(s => s.state === state && s.reason === reason), ms, `агент: ${state} ${reason}`),
    done: lines_ => lines.filter(l => l.type === 'request').length - (lines_ ?? 0),
    kill: async (how = 'SIGKILL') => { child.kill(how); await when(() => me.code !== undefined, 4000, 'агент остановлен') },
  }
  child.on('exit', (code) => { me.code = code ?? -1 })
  undo.push(async () => { child.kill('SIGKILL') })
  return me
}
/** Кто на том конце соединения: сервер или агент. */
function who(port) {
  try {
    return execFileSync('lsof', ['-nP', `-iTCP:${port}`, '-sTCP:ESTABLISHED', '-Fp']).toString().split('\n').filter(l => l[0] === 'p').map(l => Number(l.slice(1))).find(p => p !== process.pid)
  } catch { return null }
}

// ─── Сайты ───
const lab = await seed(`Demo.Pier.${tag}.S01E01.mkv`, [{ path: `Demo.Pier.${tag}.S01E01.mkv`, data: randomBytes(70_000) }])
undo.push(async () => lab.close())
const cp1251 = s => Buffer.from([...s].map((c) => { const n = c.codePointAt(0); return n < 128 ? n : n >= 0x410 && n <= 0x44F ? n - 0x410 + 0xC0 : c === 'ё' ? 0xB8 : 63 }))
async function open(answer) {
  const site = { seen: [], gone: 0, cut: 0 }
  const s = http.createServer(async (q, r) => {
    const chunks = []
    for await (const c of q) chunks.push(c)
    const u = new URL(q.url, 'http://x')
    const one = { path: u.pathname, url: q.url, headers: q.headers, body: Buffer.concat(chunks), by: site.watch ? who(q.socket.remotePort) : null }
    if (u.pathname !== '/puppet') site.seen.push(one)
    r.on('close', () => { if (!r.writableFinished) site.cut++ })
    await answer(one, r, u, q)
  }).listen(0, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return Object.assign(site, { port: s.address().port, at: `http://127.0.0.1:${s.address().port}`, last: path => site.seen.findLast(x => x.path === path), count: path => site.seen.filter(x => x.path === path).length })
}
let slow = 0
const loot = await open((_, r) => r.end('<div class=row><a href="/x.torrent">чужое</a></div>'))
/** Сайт со входом по форме, на windows-1251. */
let session = ''
const gated = await open((q, r, u) => {
  const html = (text, head = {}) => r.writeHead(200, { 'content-type': 'text/html; charset=windows-1251', ...head }).end(cp1251(text))
  const form = '<form id=login action="/enter" method=post><input name=user><input type=password name=pass></form>'
  if (u.pathname === '/enter') {
    // Форма на странице в windows-1251 — и отправить её браузер должен так же
    const sent = new TextDecoder('windows-1251').decode(Buffer.from(q.body.toString().replaceAll('+', ' ').replace(/%(..)/g, (_, x) => String.fromCharCode(Number.parseInt(x, 16))), 'latin1'))
    if (!sent.includes(`pass=${PASSWORD}`)) return html(form)
    session = word()
    return r.writeHead(302, { 'location': '/home', 'set-cookie': [`sid=${session}; Path=/; HttpOnly`, 'theme=dark; Path=/'] }).end()
  }
  if (!session || !(q.headers.cookie ?? '').includes(`sid=${session}`)) return html(form)
  if (u.pathname === '/home') return html('<a class=out>Выйти</a>')
  if (u.pathname === '/file.torrent') return r.end(lab.torrent())
  if (u.pathname === '/go') return r.writeHead(302, { location: 'magnet:?xt=urn:btih:zz&dn=Pier' }).end()
  if (u.pathname === '/away') return r.writeHead(302, { location: `http://localhost:${loot.port}/loot` }).end()
  if (u.pathname === '/big') return r.end(Buffer.alloc((16 << 20) + 1, 65))
  const row = (name, to) => `<div class=row><a href="${to}">Причал ${u.searchParams.get('q')} ${name} S01E01</a></div>`
  html(row('Demo 720p', `/file.torrent?key=${PARAM}`) + row('Demo 1080p', '/go') + row('Demo 480p', '/away') + row('Demo 360p', '/big'))
})
/** Простая лента: отвечает сразу или медленно. */
const feed = answer => open(async (q, r, u) => {
  if (slow && u.searchParams.get('q')?.includes('медленно')) await sleep(slow)
  answer?.(q, u)
  if (!r.destroyed) r.end(`<rss version="2.0"><channel><item><title>Demo Pier ${u.searchParams.get('q') ?? ''} S01E01 720p</title><link>${`magnet:?xt=urn:btih:${'0'.repeat(40)}`}</link></item></channel></rss>`)
})
const [homely, direct] = [await feed(), await feed()]

// ─── Марионетка: плагин на договоре версии 1, собранный задолго до агента ───
const puppets = stage((call, host) => act(call, host))
let inside = ''
let muffled = false
const own = await open((q, r, u, raw) => {
  if (u.pathname === '/puppet') return puppets(raw, r, q.body)
  if (u.pathname === '/enter') { inside = word(); return r.writeHead(302, { 'location': '/home', 'set-cookie': `psid=${inside}; Path=/` }).end() }
  if (u.pathname === '/poster.png') return r.writeHead(404).end()
  if (u.pathname === '/away') return r.writeHead(302, { location: `${loot.at}/loot` }).end()
  if (!inside || !(q.headers.cookie ?? '').includes(inside)) return r.writeHead(403).end()
  r.end(u.pathname === '/file.torrent' ? lab.torrent() : '<b>ок</b>')
})
async function act({ call, arg }, host) {
  const get = url => host({ op: 'fetch', method: 'GET', url })
  if (call === 'search') {
    const q = arg.words.join(' ')
    if (q === 'чужой') await get(`${loot.at}/`)
    if (q === 'наружу') await get(`${own.at}/away`)
    if (q === 'внутрь') await get('http://192.168.255.254:1/')
    let page
    try { page = await get(`${own.at}/find?key=${PARAM}`) } catch (e) { if (!muffled) throw e; return [] }
    if (page.ok.status === 403) throw Object.assign(new Error('сайт просит войти'), { code: 'login' })
    return [{ title: `Demo Pier ${q} S01E01 2160p`, link: `${own.at}/file.torrent`, sizeBytes: lab.size }, { title: `Demo Pier ${q} S01E01 1440p`, id: 'один', sizeBytes: lab.size }]
  }
  if (call === 'login') return host({ op: 'fetch', method: 'POST', url: `${own.at}/enter`, form: [['user', 'anna']] }).then(() => null)
  if (call === 'resolve') { await get(`${own.at}/details`); return { json: {}, tail: lab.torrent() } }
  if (call === 'find') { await get(`${own.at}/wiki`); return [{ id: '1', title: `Маяк ${tag}`, year: 2021, kind: 'movie', poster: `${own.at}/poster.png`, ids: {} }] }
  throw Object.assign(new Error('не умею'), { code: 'unsupported' })
}
const about = more => ({
  key: `agent-${tag}`, name: `Марионетка ${tag}`, version: '1.0.0', description: 'Проверка', author: 'DalyCinema', provides: ['indexer'], hosts: [`127.0.0.1:${own.port}`, '192.168.255.254:1'],
  settings: [{ key: 'key', label: 'Ключ', kind: 'secret' }], ...more,
})

const api = await client(base)
const get = async path => (await api('GET', path)).json
const refused = async (method, path, body) => api(method, path, body).then(() => { throw new Error(`${method} ${path}: ждали отказа`) }, e => e.message)
const state = () => get('/api/admin/agent')
const indexer = async id => (await get('/api/admin/indexers')).find(i => i.id === id)
const plugin = async id => (await get('/api/admin/plugins')).find(p => p.id === id)
const test = async id => (await api('POST', `/api/admin/indexers/${id}/test`)).json
const quality = ['streak', 'paused_until', 'last_error', 'searches', 'failures']
const record = id => sql(`SELECT ${quality.filter(c => c !== 'failures').join(' || \'|\' || ').replace(/paused_until|last_error/g, c => `coalesce(${c}::text, '-')`)} FROM indexers WHERE id = :'id';`, { id })
let n = 0
/** Новый запрос каждый раз: прежний ответ сервер помнит. */
const fresh = () => `demo pier ${tag}${++n}`
const search = async (q = fresh()) => (await get(`/api/releases?q=${enc(q)}&kind=series`))
async function live(q) {
  const r = await fetch(`${base}/api/releases/live?q=${enc(q)}&kind=series`, { headers: { authorization: `Bearer ${admin.token}` } })
  const events = []
  let text = ''
  const from = Date.now()
  for await (const chunk of r.body.pipeThrough(new TextDecoderStream())) {
    text += chunk
    for (let end; (end = text.indexOf('\n\n')) >= 0; text = text.slice(end + 2)) {
      const line = k => text.slice(0, end).split('\n').find(l => l.startsWith(`${k}:`))?.slice(k.length + 1).trim()
      if (line('data')) events.push({ kind: line('event'), at: Date.now() - from, ...JSON.parse(line('data')) })
    }
  }
  return { events, of: id => events.findLast(e => e.kind === 'source' && e.id === id), names: Object.fromEntries((events[0].sources ?? []).map(s => [s.name, s.id])) }
}

let failed = false
const admin = person(`Админ ${tag}`, 'viewer,downloader,admin')
const viewer = person(`Зритель ${tag}`, 'viewer')
const secrets = [PASSWORD, enc(PASSWORD), KEY, PARAM]
try {
  // ─── Токен ───
  await api('DELETE', '/api/admin/agent/token')
  const none = await state()
  need(Object.keys(none).sort().join() === 'homeNetwork,host,hub,online,os,since,thisComputer,token,tookMs,version' && none.token === null && none.hub === null && !none.online, 'агента ещё нет')
  const first = (await api('POST', '/api/admin/agent/token')).json
  undo.unshift(() => api('DELETE', '/api/admin/agent/token'))
  secrets.push(first.token)
  const made = await state()
  need(/^dca_[\w-]{40,}$/.test(first.token) && made.token.id === first.id && made.token.createdAt && made.token.lastSeenAt === null && !JSON.stringify(made).includes(first.token), 'токен показан один раз')
  need(!sql('SELECT row_to_json(a)::text FROM home_agent a;').includes(first.token), 'в базе от него только хеш')
  need((await viewer('GET', '/api/admin/agent')).status === 403 && (await viewer('POST', '/api/admin/agent/token')).status === 403 && (await viewer('DELETE', '/api/admin/agent/token')).status === 403, 'токен — дело администратора')
  const ask = async (path, token) => (await fetch(base + path, { headers: { authorization: `Bearer ${token}` } })).status
  need(await ask('/api/agent/status', first.token) === 200 && await ask('/api/agent/status', admin.token) === 401 && await ask('/api/agent/status', `dca_${word()}`) === 401 && (await dial(admin.token)).status === 401 && (await dial('')).status === 401 && (await dial(`dca_${word()}`)).status === 401, 'к агенту пускает только его токен: ни сеанс, ни выдуманный')
  need((await Promise.all(['/api/me', '/api/titles', '/api/admin/agent', '/api/admin/indexers', '/api/releases?q=a', '/api/me/live'].map(p => ask(p, first.token)))).every(s => [401, 404].includes(s)), 'а сам он больше ничего не открывает')

  // ─── Режим приложения ───
  const config = { server: base, token: first.token, homeNetwork: false, thisComputer: true, name: `Мак ${tag}` }
  const bad = agent({ ...config, token: `dca_${word()}${word()}${word()}` })
  await bad.on('refused', 'bad_token')
  const open_ = agent({ ...config, server: 'http://cinema.example' })
  await open_.on('refused', 'insecure')
  const lost = agent({ ...config, server: 'http://localhost:1' })
  await lost.on('offline', 'unreachable')
  need(bad.states()[0].state === 'connecting' && bad.states()[0].server === new URL(base).origin && !open_.states().some(s => s.state === 'connecting'), '--stdio: неверный токен, адрес без https и мёртвый сервер — разные причины')
  bad.child.stdin.write('{"type":"stop"}\n')
  open_.child.stdin.end()
  lost.child.stdin.write('мусор\n{"type":"новое"}\n{"type":"stop"}\n')
  await when(() => [bad, open_, lost].every(a => a.code === 0), 3000, 'выход по команде')
  need(true, '--stdio: по команде и по закрытому stdin агент выходит')
  // Вытесненный место не отбирает, даже если сервер за это время пропадал. Он ждёт до минуты, поэтому ответ — в конце
  const spares = []
  const humble = (async () => {
    let calls = 0
    const port = await pose((link) => {
      // Второй раз — будто сервер перезапускается
      if (++calls === 2) return null
      return (op, body) => {
        if (op !== 1) return
        spares.push(JSON.parse(body).spare)
        if (spares.length === 1) return link.send(8, Buffer.from([4001 >> 8, 4001 & 255]))
        if (spares.length === 2) link.json({ type: 'welcome', protocol: 1 })
        setTimeout(() => link.end(), 100)
      }
    })
    const me = agent({ ...config, server: `http://localhost:${port}` })
    await when(() => spares.length === 3, 75_000, 'вытесненный пробует снова')
    me.child.stdin.end()
    return calls
  })()
  humble.catch(() => {})
  // Песочница приложения: на диск не пишет, домашнюю папку не читает
  const jail = process.platform === 'darwin' ? ['sandbox-exec', '-p', `(version 1)(allow default)(deny file-write*)(allow file-write* (literal "/dev/null"))(deny file-read* (subpath "${process.env.HOME}/Documents/Нет") (subpath "${process.env.HOME}/.config"))`] : []
  let a = agent(config, jail)
  await a.on('online')
  const seen = await when(async () => { const s = await state(); return s.tookMs !== null && s }, 5000, 'задержка')
  need(seen.online && seen.host === `Мак ${tag}` && seen.version && seen.os && !seen.homeNetwork && seen.thisComputer && seen.since && seen.token.lastSeenAt && seen.tookMs < 1000, `агент на связи и рассказал о себе${jail.length ? ', хотя писать на диск ему нельзя' : ''} (${seen.tookMs} мс)`)

  // ─── Кто куда ходит ───
  const add = async body => { const i = (await api('POST', '/api/admin/indexers', body)).json; undo.unshift(() => api('DELETE', `/api/admin/indexers/${i.id}`)); return i }
  const rss = (name, site, more) => add({ name: `${name} ${tag}`, kind: 'rss', url: `${site.at}/rss?q={q}&key=${PARAM}`, config: { delayMs: 0, fields: {} }, ...more })
  const [home, plain] = [await rss('Домашний', homely, { viaAgent: true }), await rss('Прямой', direct)]
  need(home.viaAgent === true && plain.viaAgent === false, 'по умолчанию источник ходит сам')
  homely.watch = direct.watch = true
  const both = await search()
  const agentPid = () => Number(jail.length ? execFileSync('pgrep', ['-P', String(a.child.pid)]).toString() || a.child.pid : a.child.pid)
  let pid = a.child.pid
  try { pid = agentPid() } catch { /* sandbox-exec сам становится агентом */ }
  need(both.items.some(i => i.indexer === home.name) && both.items.some(i => i.indexer === plain.name) && !both.failed.length, 'находки обоих в одной выдаче')
  need(homely.last('/rss').by === pid && direct.last('/rss').by && direct.last('/rss').by !== pid, 'к одному сайту пришёл агент, к другому — сам сервер')
  need(homely.last('/rss').headers['user-agent'] === direct.last('/rss').headers['user-agent'] && a.lines.some(l => l.type === 'request' && l.source === home.name && l.host === '127.0.0.1' && l.ok), 'оба называют себя одинаково, агент сообщил о запросе без адреса страницы')
  homely.watch = direct.watch = false

  // ─── Источник со входом ───
  const config_ = { rows: '.row', delayMs: 0, login: '#login', auth: { url: `${gated.at}/login`, fields: { user: '{username}', pass: '{password}' }, check: '.out' }, fields: { title: { select: 'a' }, link: { select: 'a', attr: 'href' } } }
  gated.watch = true
  const lock = await add({ name: `Вход ${tag}`, kind: 'html', url: `${gated.at}/find?q={q}`, config: config_, username: 'anna', password: PASSWORD, viaAgent: true })
  const word1 = fresh()
  const rows = (await search(word1)).items.filter(i => i.indexer === lock.name)
  secrets.push(session)
  need(rows.length === 4 && rows.every(r => r.title.startsWith('Причал demo pier')), 'вошёл по форме, windows-1251 прочитана')
  need(gated.seen.every(s => s.by === pid) && gated.last('/find').headers.cookie.includes('theme=dark'), 'и вход, и поиск — через агента, обе cookie вернулись сайту')
  gated.watch = false
  const kept = sql('SELECT coalesce(session, \'\') || coalesce(password, \'\') FROM indexers WHERE id = :\'id\';', { id: lock.id })
  need(kept.includes('v1.') && !kept.includes(session), 'сессия — в базе сервера и зашифрована')
  const take = what => api('POST', '/api/downloads/inspect', { source: rows.find(r => r.title.includes(what)).source })
  need((await take('720p')).json.infoHash === lab.hash && gated.last('/file.torrent').headers.cookie.includes(session), '.torrent забрал агент, с cookie')
  const magnet = await take('1080p').then(() => '', e => e.message)
  need(gated.count('/go') === 1 && magnet && !magnet.includes('не получилось получить'), 'magnet из переадресации дошёл до сервера')
  await take('480p').then(() => '', e => e.message)
  const far = loot.last('/loot')
  need(far && !far.headers.cookie && !JSON.stringify(far.headers).includes(session), 'на другой сайт cookie не ушли')
  const big = await take('360p').then(() => '', e => e.message)
  need(/больше \d+ МБ/.test(big), 'слишком большой ответ не читается')

  // ─── Плагин ───
  const install = async (wasm) => {
    const r = await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { 'authorization': `Bearer ${admin.token}`, 'content-type': 'application/wasm' }, body: wasm })
    const p = (await api('POST', '/api/admin/plugins', { token: (await r.json()).token })).json
    undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
    return p
  }
  const change = async (id, body) => (await api('PATCH', `/api/admin/plugins/${id}`, body)).json
  let p = await install(puppet(about(), own.port, 1))
  need(p.viaAgent === false, 'плагин по умолчанию ходит сам')
  p = await change(p.id, { enabled: true, home: true, viaAgent: true, values: { key: KEY } })
  const s = (await get('/api/admin/indexers')).find(i => i.pluginId === p.id)
  need(p.viaAgent && s.viaAgent, 'флаг плагина виден и у его источника')
  await api('PATCH', `/api/admin/indexers/${s.id}`, { viaAgent: false })
  need(!(await plugin(p.id)).viaAgent && !(await indexer(s.id)).viaAgent, 'с карточки источника меняется тот же флаг')
  await api('PATCH', `/api/admin/indexers/${s.id}`, { viaAgent: true })
  own.watch = true
  const mine = (await search()).items.filter(i => i.indexer === s.name)
  secrets.push(inside)
  need(mine.length === 2 && own.count('/enter') === 1, 'плагин версии 1 без пересборки: поиск и вход')
  for (const r of mine) need((await api('POST', '/api/downloads/inspect', { source: r.source })).json.infoHash === lab.hash, r.title.includes('2160p') ? '.torrent по ссылке плагина' : 'resolve отдал файл сам')
  need(own.count('/details') === 1 && own.count('/file.torrent') === 1 && own.seen.every(x => x.by === pid), 'всё это — через агента')
  const tryPlugin = async q => (await api('POST', `/api/admin/plugins/${p.id}/test`, { q })).json.error
  const strays = loot.seen.length
  need((await tryPlugin('чужой')).includes('нет в его описании') && (await tryPlugin('наружу')).includes('нет в его описании') && loot.seen.length === strays, 'чужой адрес и переадресация к нему закрыты ещё на сервере')
  need((await tryPlugin('внутрь')).includes('закрыта домашняя сеть'), 'домашнюю сеть агент не открыл: в нём она выключена')
  await change(p.id, { home: false })
  const [asked, done] = [own.seen.length, a.done()]
  need((await tryPlugin('ещё')).includes('домашнюю сеть') && own.seen.length === asked && a.done() === done, 'без «Домашней сети» у плагина до агента дело не доходит')
  await change(p.id, { home: true })

  const info = await install(puppet(about({ key: `wiki-${tag}`, name: `Вики ${tag}`, provides: ['metadata'], settings: [] }), own.port, 2))
  await change(info.id, { enabled: true, home: true, viaAgent: true })
  const found = await fetch(`${base}/api/discover/live?q=${enc(`Маяк ${tag}`)}`, { headers: { authorization: `Bearer ${admin.token}` } }).then(r => r.text())
  need(found.includes(`Маяк ${tag}`) && own.last('/wiki').by === pid, 'плагин информации — тоже через агента')
  own.watch = false

  // ─── Чужому серверу агент не верит ───
  const told = new Map()
  let evil
  const trap = await pose((link) => {
    evil = link
    return (op, body) => {
      if (op === 2) { const one = told.get(body.readUInt32BE(0)); if (one) one.size += body.length - 4; return }
      if (op !== 1) return
      const m = JSON.parse(body)
      if (m.type === 'hello') return evil.json({ type: 'welcome', protocol: 1 })
      const one = told.get(m.id)
      if (m.type === 'head') one.status = m.status
      if (m.type === 'end' || m.type === 'fault') one.end = m.fault ?? { kind: 'ok' }
    }
  })
  let id = 0
  const order = (url, more = {}) => {
    const one = { size: 0 }
    told.set(++id, one)
    evil.json({ type: 'ask', id, source: 'зло', method: 'GET', url, headers: [], body: null, hosts: [new URL(url).host], home: 'yes', max: 1 << 30, leftMs: 60_000, ...more })
    return one
  }
  const answer = async (url, more) => { const one = order(url, more); await when(() => one.end, 8000, `ответ агента: ${url}`); return one }
  const careful = agent({ server: `http://localhost:${trap}`, token: `dca_${word()}${word()}`, homeNetwork: false, thisComputer: false, name: 'x' })
  await careful.on('online')
  const before = loot.seen.length
  const inner = ['127.0.0.1', '2130706433', '0x7f.1', '0177.0.0.1', '127.1', '0.0.0.0', '[::1]', '[::ffff:127.0.0.1]', 'localhost'].map(h => `http://${h}:${loot.port}/`)
  for (const url of [...inner, `http://${hostname()}:${loot.port}/`]) {
    const kinds = [(await answer(url)).end, (await answer(url, { home: 'no' })).end].map(f => f.kind)
    if (!kinds.every(k => ['shut', 'closed', 'connect'].includes(k))) throw new Error(`${url}: ${kinds}`)
  }
  need(loot.seen.length === before, `свой компьютер закрыт, как его ни запиши (${inner.length} видов и собственное имя)`)
  for (const h of ['10.0.0.1', '192.168.0.1', '172.16.0.1', '169.254.169.254', '100.64.0.1', '[fd00::1]', '[fe80::1]', '[::ffff:10.0.0.1]']) if (!['shut', 'closed'].includes((await answer(`http://${h}/`)).end.kind)) throw new Error(h)
  need(true, 'домашняя сеть и служебные адреса — тоже')
  need((await answer(`http://${loot.at.slice(7)}/`, { hosts: ['a.example'] })).end.kind === 'alien' && ['alien', 'other'].includes((await answer('ftp://127.0.0.1/')).end.kind), 'адрес вне списка и чужую схему агент не открывает')
  careful.child.stdin.end()
  const bold = agent({ server: `http://localhost:${trap}`, token: `dca_${word()}${word()}`, homeNetwork: false, thisComputer: true, name: 'x' })
  await bold.on('online')
  await sleep(100)
  const fat = await answer(`${gated.at}/big`, { headers: [['cookie', `sid=${session}`]] })
  need(fat.end.kind === 'too_big' && fat.size > 15 << 20 && fat.size <= 16 << 20, 'больше 16 МБ не отдаст, сколько бы ни просили')
  const many = Array.from({ length: 60 }, () => order(`${homely.at}/rss?q=медленно`))
  slow = 3000
  await sleep(500)
  need(many.filter(m => m.end?.kind === 'busy').length >= 20, 'шестьдесят запросов разом — лишним отказано')
  evil.end()
  bold.child.stdin.end()
  slow = 0

  // ─── Чужому агенту не верит сервер ───
  const [aWas, sWas] = [a.states().length, await state()]
  let liar
  const lies = []
  const got = await dial(first.token, (op, body) => {
    if (op !== 1) return
    const m = JSON.parse(body)
    if (m.type !== 'ask') return
    lies.push(m)
    liar.json({ type: 'head', id: m.id, status: 200, headers: [['content-type', 'text/xml']] })
    for (let i = 0; i < 80; i++) liar.send(2, part(m.id, Buffer.alloc(256 << 10, 65)))
    liar.json({ type: 'end', id: m.id })
  })
  liar = got.link
  liar.json(hello())
  await a.on('refused', 'replaced', 4000, aWas)
  need((await state()).host === 'чужой' && (await state()).since !== sWas.since, 'второй агент вытеснил первого, и тот об этом знает')
  const lied = await test(home.id)
  need(!lied.ok && /больше \d+ МБ/.test(lied.error) && lies[0].hosts.length === 1 && !('cookie' in Object.fromEntries(lies[0].headers)), 'сколько бы агент ни прислал, лишнего сервер не примет')
  const second = (await api('POST', '/api/admin/agent/token')).json
  secrets.push(second.token)
  need(second.id !== first.id && !(await state()).online && await ask('/api/agent/status', first.token) === 401, 'новый токен сразу отключил прежний')
  await a.kill()

  // ─── Агента нет ───
  const marks = [record(home.id), record(lock.id), record(s.id)]
  const wasPlugin = sql('SELECT row(calls, failures, last_error, resting_until)::text FROM plugins WHERE id = :\'id\';', { id: p.id })
  const logged = () => Number(sql('SELECT count(*) FROM plugin_log WHERE plugin_id = :\'id\';', { id: p.id }))
  const lines = logged()
  const hits = homely.seen.length + own.seen.length + gated.seen.length
  for (let i = 0; i < 6; i++) await test(home.id)
  const [off, took] = await timed(() => search())
  const errors = Object.fromEntries(off.failed.map(f => [f.indexer, f]))
  need(off.items.some(i => i.indexer === plain.name) && [home, lock, s].every(i => errors[i.name]?.code === 'agent_offline' && errors[i.name].error === 'домашний агент не на связи') && !errors[plain.name], `агента нет: молчат только те, кто ходит через него (${took} мс)`)
  const flow = await live(fresh())
  const row = flow.of(flow.names[home.name])
  need(row.state === 'offline' && row.error === 'домашний агент не на связи' && row.at < 1000 && flow.of(flow.names[plain.name]).state === 'done', `живой поиск говорит об этом сразу (${row.at} мс)`)
  const refusal = await test(home.id)
  need(!refusal.ok && refusal.code === 'agent_offline' && (await tryPlugin('ещё')) === 'домашний агент не на связи', 'проверка источника и плагина называет причину')
  // Полученное раньше сервер ещё помнит, поэтому берём то, чего не открывали удачно
  const gone = await refused('POST', '/api/downloads/inspect', { source: rows.find(r => r.title.includes('480p')).source })
  need(gone.includes('409') && gone.includes('agent_offline'), 'раздачу без агента не открыть, и видно почему')
  need((await search(word1)).items.filter(i => i.indexer === lock.name).length === 4, 'найденное раньше никуда не делось')
  muffled = true
  need((await tryPlugin('молча')) === 'домашний агент не на связи', 'плагин проглотил ошибку — сервер всё равно её знает')
  muffled = false
  need([record(home.id), record(lock.id), record(s.id)].join() === marks.join() && sql('SELECT row(calls, failures, last_error, resting_until)::text FROM plugins WHERE id = :\'id\';', { id: p.id }) === wasPlugin && logged() === lines, 'ни отказов в счёт, ни паузы, ни строк в журнале')
  need(homely.seen.length + own.seen.length + gated.seen.length === hits, 'и сервер не пошёл туда сам')

  // ─── Вернулся, пропал посреди запроса, завис ───
  a = agent({ ...config, token: second.token })
  await a.on('online')
  need((await test(home.id)).ok && (await search()).items.some(i => i.indexer === lock.name), 'вернулся — всё работает само, и входить заново не пришлось')
  const count = gated.count('/enter')
  slow = 20_000
  const mid = timed(() => search(`${fresh()} медленно`))
  await when(() => homely.last('/rss').url.includes(enc('медленно')), 5000, 'запрос у сайта')
  await a.kill()
  const [half, wait] = await mid.catch(() => [null, 0])
  // Прямой источник отвечает тоже медленно, поэтому ждём только причину
  need(half.failed.find(f => f.indexer === home.name)?.code === 'agent_offline', `пропал посреди запроса — у источника та же причина (весь поиск ${wait} мс)`)
  a = agent({ ...config, token: second.token })
  await a.on('online')
  const cut = homely.cut
  const quit = new AbortController()
  const quitted = fetch(`${base}/api/releases/live?q=${enc(`${fresh()} медленно`)}&kind=series`, { headers: { authorization: `Bearer ${admin.token}` }, signal: quit.signal }).then(r => r.text()).catch(() => null)
  const heard = homely.seen.length
  await when(() => homely.seen.length > heard, 5000, 'запрос у сайта')
  quit.abort()
  await quitted
  await when(() => homely.cut > cut, 4000, 'запрос агента прерван')
  need(true, 'человек ушёл — агент бросил запрос к сайту')
  slow = 0
  a.child.kill('SIGSTOP')
  const [frozen, froze] = await timed(() => test(home.id))
  need(!frozen.ok && frozen.code === 'agent_offline' && froze < 12_000 && !(await state()).online, `завис — сервер понял это сам за ${(froze / 1000).toFixed(1)} с`)
  const states = a.states().length
  a.child.kill('SIGCONT')
  await a.on('online', null, 15_000, states)
  need((await test(home.id)).ok && record(home.id).startsWith('0|'), 'отвис — подключился снова')
  need(gated.count('/enter') === count, 'сессии всё это пережили')

  // ─── Дорога ───
  const pace = async (i) => { const all = []; for (let k = 0; k < 15; k++) { await sleep(120); all.push((await timed(() => test(i)))[1]) } return all.sort((x, y) => x - y)[7] }
  const [there, straight] = [await pace(home.id), await pace(plain.id)]
  need(there - straight < 60, `на localhost запрос через агента ${there} мс, прямой ${straight} мс`)

  await ownAgents({ base, tag, tmp, bin, undo, secrets, person, dial, hello, when, api, search, shared: a, sharedSource: home.name })

  // ─── Отзыв ───
  const at = a.states().length
  const [, cutoff] = await timed(async () => { await api('DELETE', '/api/admin/agent/token'); await a.on('refused', 'bad_token', 3000, at) })
  need((await state()).token === null && (await dial(second.token)).status === 401, `отзыв рвёт связь сразу (${cutoff} мс)`)
  await a.kill('SIGTERM')
  need(a.code === 0, 'SIGTERM — обычный выход')

  // ─── Без приложения: файл настроек ───
  const third = (await api('POST', '/api/admin/agent/token')).json
  secrets.push(third.token)
  const file = join(tmp, 'agent.json')
  const cli = (args, input) => { try { return { ok: true, text: execFileSync(bin, args, { env: { PATH: process.env.PATH, HOME: join(tmp, 'home'), DALYCINEMA_AGENT_CONFIG: file }, input, stdio: ['pipe', 'pipe', 'pipe'] }).toString() } } catch (e) { return { ok: false, text: String(e.stderr) } } }
  need(cli(['status']).text.includes('ещё не настроен') && cli(['setup'], `${base}\ndca_${word()}${word()}${word()}\n`).text.includes('не принял токен') && !existsSync(file), 'setup: неверный токен не сохраняется')
  const oops = cli(['setup', `--token=${third.token}`])
  need(!oops.ok && !oops.text.includes(third.token), 'токен аргументом не принимается и в ошибке не повторяется')
  const setup = cli(['setup', '--this-computer'], `${base}\n${third.token}\n`)
  need(setup.ok && (statSync(file).mode & 0o777) === 0o600 && !setup.text.includes(third.token), 'setup: файл открыт только хозяину')
  const run = spawn(bin, ['run'], { env: { PATH: process.env.PATH, HOME: join(tmp, 'home'), DALYCINEMA_AGENT_CONFIG: file } })
  undo.push(async () => { run.kill('SIGKILL') })
  run.stderr.on('data', d => said.push(String(d)))
  await when(async () => (await state()).online, 5000, 'агент из файла')
  need(cli(['status']).text.includes('На связи') && (await test(home.id)).ok, 'run и status работают по файлу')
  const unit = cli(['unit']).text
  need(unit.includes(bin) && unit.includes('run') && !unit.includes('dca_'), 'unit печатает файл автозапуска без токена')
  run.kill()

  need(await humble >= 4 && spares.join() === 'false,true,false', 'вытесненный места не отбирает и после перезапуска сервера, а побыв на связи — снова обычный')

  // ─── Следы ───
  const log = ['server.log'].map(f => join(root, f)).filter(existsSync).map(f => readFileSync(f, 'utf8')).join('')
  const spoken = said.join('')
  const stored = sql('SELECT coalesce(string_agg(text, \' \'), \'\') FROM plugin_log; SELECT string_agg(coalesce(last_error, \'\'), \' \') FROM indexers; SELECT string_agg(coalesce(last_error, \'\'), \' \') FROM plugins;')
  need(secrets.every(x => x && !log.includes(x) && !spoken.includes(x) && !stored.includes(x)), `ни токенов, ни cookie, ни параметров адресов${log ? ' в журнале сервера,' : ''} в словах агента и в базе`)
  need(!spoken.includes('/rss') && !spoken.includes('/find') && !existsSync(join(tmp, 'home')) && readdirSync(tmp).join() === 'agent.json', 'агент не назвал ни одной страницы и ничего не записал')
} catch (e) {
  failed = true
  console.error('✗', e)
} finally {
  for (const f of undo) await f().catch(e => console.error('уборка:', e.message))
  rmSync(tmp, { recursive: true, force: true })
}
if (failed) process.exit(1)
console.log('✓ домашний агент работает')
process.exit(0)
