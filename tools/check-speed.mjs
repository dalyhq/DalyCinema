#!/usr/bin/env node
// Скорость плагинов и поиска на живом сервере, без интернета: свои сайты на 127.0.0.1 с заданной задержкой.
// Нужны psql, cargo, цель wasm32-unknown-unknown у stable и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
// Дан файл сервера — меряется ещё и холодный запуск: рядом поднимается второй на соседнем порту с той же базой.
//   node tools/check-speed.mjs [http://localhost:8500] [target/debug/dalycinema] [--measure]
// --measure — только цифры, без сверки с целями: так снимается «было» у прежней сборки.
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'
import { env, need, people, root, sleep } from './lab.mjs'

const measure = process.argv.includes('--measure')
const [base = 'http://localhost:8500', binary] = process.argv.slice(2).filter(a => !a.startsWith('--'))
const tag = randomBytes(3).toString('hex')
const undo = []
const admin = people(base, undo)(`Скорость ${tag}`, 'viewer,downloader,admin')
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async path => ok(await admin('GET', path), path)
const table = []
/** Строка таблицы и сверка с целью. */
const goal = (what, ms, max) => {
  table.push([what, Math.round(ms * 10) / 10, max])
  if (measure || max === undefined) console.log(' ', what, `${Math.round(ms * 10) / 10} мс`)
  else need(ms < max, `${what}: ${Math.round(ms * 10) / 10} мс (цель — меньше ${max})`)
}
const at = (list, part) => list.toSorted((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * part))]
async function clock(times, f) {
  const out = []
  for (let i = 0; i < times; i++) { const t = performance.now(); await f(i); out.push(performance.now() - t) }
  return out
}

// ─── Плагин-зеркало: на любой вызов запрашивает свой адрес и отдаёт ответ сайта как свой ───
const frame = (json) => { const j = Buffer.from(JSON.stringify(json)); const n = Buffer.alloc(4); n.writeUInt32LE(j.length); return Buffer.concat([n, j]) }
const hex = b => [...b].map(x => `\\${x.toString(16).padStart(2, '0')}`).join('')
function mirror(key, port) {
  const told = frame({ ok: { key, name: `Зеркало ${key}`, version: '1.0.0', provides: ['indexer'], hosts: [`127.0.0.1:${port}`] } })
  const ask = frame({ op: 'fetch', method: 'GET', url: `http://127.0.0.1:${port}/`, raw: true })
  return execFileSync('cargo', ['run', '-q', '-p', 'dalycinema-plugin', '--example', 'wat'], { cwd: root, maxBuffer: 32 << 20, input: `(module
    (import "dalycinema" "host" (func $host (param i32 i32) (result i64)))
    (memory (export "memory") 4)
    (global $next (mut i32) (i32.const 65536))
    (data (i32.const 1024) "${hex(told)}") (data (i32.const 8192) "${hex(ask)}")
    (func (export "dc_abi") (result i32) (i32.const 1))
    (func (export "dc_alloc") (param $n i32) (result i32)
      (global.get $next) (global.set $next (i32.add (global.get $next) (local.get $n))))
    (func (export "dc_describe") (result i64) (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const ${told.length})))
    (func (export "dc_call") (param i32 i32) (result i64) (local $r i64) (local $p i32) (local $skip i32)
      (local.set $r (call $host (i32.const 8192) (i32.const ${ask.length})))
      (local.set $p (i32.wrap_i64 (i64.shr_u (local.get $r) (i64.const 32))))
      (local.set $skip (i32.add (i32.const 4) (i32.load (local.get $p))))
      (i64.or (i64.shl (i64.extend_i32_u (i32.add (local.get $p) (local.get $skip))) (i64.const 32))
        (i64.extend_i32_u (i32.sub (i32.wrap_i64 (local.get $r)) (local.get $skip))))))` })
}
/** Сайт, который отвечает одной раздачей через `wait` мс; `null` — не отвечает никогда. */
async function site(name, wait) {
  const s = http.createServer((_, r) => {
    s.asked++
    if (wait === null) return
    setTimeout(() => r.end(frame({ ok: [{ title: `Demo Pier ${name} 1080p`, link: `magnet:?xt=urn:btih:${randomBytes(20).toString('hex')}`, seeders: 5, sizeBytes: 1e9 }] })), wait)
  }).listen(0, '127.0.0.1')
  s.asked = 0
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return s
}
async function install(wasm) {
  const r = await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { 'authorization': `Bearer ${admin.token}`, 'content-type': 'application/wasm' }, body: wasm })
  if (!r.ok) throw new Error(`inspect: ${r.status} ${await r.text()}`)
  const p = ok(await admin('POST', '/api/admin/plugins', { token: (await r.json()).token }), 'установка')
  undo.unshift(async () => { await admin('DELETE', `/api/admin/plugins/${p.id}`) })
  return p
}
const set = async (p, body) => ok(await admin('PATCH', `/api/admin/plugins/${p.id}`, body), 'настройки')

/** Живой поиск: сколько прошло до каждого события. `null` — сервер так ещё не умеет. */
async function live(path) {
  const started = performance.now()
  const r = await fetch(base + path, { headers: { authorization: `Bearer ${admin.token}` } })
  if (!r.headers.get('content-type')?.startsWith('text/event-stream')) { await r.text(); return null }
  const events = []
  let text = ''
  for await (const chunk of r.body.pipeThrough(new TextDecoderStream())) {
    text += chunk
    for (let end; (end = text.indexOf('\n\n')) >= 0; text = text.slice(end + 2)) {
      const line = k => text.slice(0, end).split('\n').find(l => l.startsWith(`${k}:`))?.slice(k.length + 1).trim()
      if (line('data')) events.push({ kind: line('event'), at: performance.now() - started, ...JSON.parse(line('data')) })
    }
  }
  return events
}

let failed = false
try {
  // ─── Двадцать плагинов: настоящий, собранный из Rust, под разными ключами ───
  execFileSync('cargo', ['+stable', 'build', '-q', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'blender'], { cwd: join(root, 'examples/plugins') })
  const real = readFileSync(join(root, 'examples/plugins/target/wasm32-unknown-unknown/release/blender.wasm'))
  const twenty = []
  for (let i = 0; i < 20; i++) {
    const copy = Buffer.from(real)
    const key = `s${tag}-${String(i).padStart(2, '0')}xxx`
    let found = 0
    for (let p = 0; (p = copy.indexOf('blender-films', p)) >= 0; p += 13) { copy.write(key, p); found++ }
    if (!found || key.length !== 13) throw new Error('в примере blender не нашёлся его ключ')
    twenty.push(await install(copy))
  }
  // ─── Накладные расходы: вызов без сети. Рядом — такой же запрос без плагина ───
  const first = twenty[0]
  const call = async () => { const r = ok(await admin('POST', `/api/admin/plugins/${first.id}/test`, {}), 'вызов'); if (!r.ok) throw new Error(r.error) }
  await call()
  const plain = await clock(200, () => get(`/api/admin/plugins/${first.id}/log`))
  const calls = await clock(200, call)
  goal('обычный запрос без плагина, p95', at(plain, 0.95))
  goal('вызов плагина без сети, p50', at(calls, 0.5))
  goal('вызов плагина без сети, p95', at(calls, 0.95), 5)
  const crowd = await clock(5, () => Promise.all(twenty.map(async p => ok(await admin('POST', `/api/admin/plugins/${p.id}/test`, {}), 'вызов'))))
  goal('по вызову двадцати плагинов сразу', at(crowd, 0.5))
  for (const p of twenty) await set(p, { enabled: true })

  // ─── Поиск: быстрый, медленный и мёртвый источники ───
  const sites = { fast: await site('fast', 100), slow: await site('slow', 8000), dead: await site('dead', null) }
  const sources = {}
  for (const [name, s] of Object.entries(sites)) {
    sources[name] = await install(mirror(`m${tag}-${name}`, s.address().port))
    await set(sources[name], { home: true, enabled: true })
  }
  const path = q => `/api/releases?q=${encodeURIComponent(q)}`
  const hot = await live(`/api/releases/live?q=${encodeURIComponent('demo pier')}`)
  if (hot) {
    goal('первый результат поиска (сайт отвечает за 100 мс)', hot.find(e => e.kind === 'items').at, 400)
    goal('живой поиск кончился (один источник молчит)', hot.at(-1).at, 16_000)
  } else {
    const [whole] = await clock(1, () => get(path('demo pier')))
    goal('первый результат поиска (сайт отвечает за 100 мс)', whole, 400)
    goal('живой поиск кончился (один источник молчит)', whole, 16_000)
  }
  const again = await clock(20, () => get(path('demo pier')).then((r) => { if (!r.items.length) throw new Error('повторный поиск пуст') })).catch(async (e) => { if (!measure) throw e; return [NaN] })
  goal('повтор того же поиска, p95', at(again, 0.95), 30)
  for (const name of ['slow', 'dead']) await set(sources[name], { enabled: false })
  const asked = sites.fast.asked
  await Promise.all(Array.from({ length: 8 }, () => get(path(`demo pier ${tag}`))))
  console.log('  восемь одинаковых поисков сразу — запросов к сайту:', sites.fast.asked - asked)
  if (!measure) need(sites.fast.asked - asked === 1, 'одинаковый поиск, идущий сейчас, — один на всех')

  // ─── Холодный запуск ───
  if (binary) {
    const port = Number(new URL(base).port) + 1
    const cold = `http://localhost:${port}`
    const ask = async (path, method = 'GET') => { const r = await fetch(cold + path, { method, headers: { 'authorization': `Bearer ${admin.token}`, 'content-type': 'application/json' }, ...(method === 'POST' && { body: '{}' }) }); if (!r.ok) throw new Error(`${path}: ${r.status} ${await r.text()}`); return r.text() }
    const launch = async () => {
      const child = spawn(binary, { env: { ...process.env, ...env, DALYCINEMA_LISTEN: `127.0.0.1:${port}`, DALYCINEMA_PUBLIC_URL: cold }, stdio: 'ignore' })
      const started = performance.now()
      while (!await fetch(`${cold}/api/health`).then(r => r.ok, () => false)) { if (performance.now() - started > 30_000) throw new Error('второй сервер не поднялся'); await sleep(10) }
      return { up: performance.now() - started, stop: () => new Promise((r) => { child.once('exit', r); child.kill() }) }
    }
    const s = await launch()
    try {
      goal('запуск сервера с двадцатью плагинами', s.up, 3000)
      const [one] = await clock(1, () => ask(`/api/admin/plugins/${first.id}/test`, 'POST'))
      goal('первый вызов плагина сразу после запуска', one, 500)
      const [page] = await clock(1, () => ask('/api/explore'))
      goal('первый «Обзор» после запуска, с двадцатью полками плагинов', page, 2000)
      const pages = await clock(20, () => ask('/api/explore'))
      goal('«Обзор» дальше, p95', at(pages, 0.95))
      const list = await clock(20, () => ask('/api/admin/plugins'))
      goal('страница плагинов, p95', at(list, 0.95), 100)
    } finally { await s.stop() }
  }
} catch (e) { failed = true; console.error('✗', e.stack) }
for (const f of undo) await f().catch((e) => { failed = true; console.error('✗ уборка:', e.message) })
console.log(JSON.stringify(table))
process.exit(failed ? 1 : 0)
