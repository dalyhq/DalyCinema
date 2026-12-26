#!/usr/bin/env node
// Остановка сервера, пока плагины висят: docker даёт на неё десять секунд. Запускает второй сервер на :8612 со своей
// папкой данных и той же базой, поэтому база нужна отдельная. Нужны psql и cargo.
//   node tools/check-stop.mjs <адрес> <сервер>
import { spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { env, need, people, sleep, until } from './lab.mjs'
import { Stop, puppet, stage } from './puppet.mjs'

const binary = process.argv[3] ?? 'target/debug/dalycinema'
const base = 'http://localhost:8612'
const data = mkdtempSync(join(tmpdir(), 'dalycinema-stop-'))
const undo = []
const tag = randomBytes(3).toString('hex')
const admin = people(base, undo)(`Админ ${tag}`, 'viewer,downloader,admin')
let server, plugin
async function start() {
  server = spawn(binary, { stdio: 'ignore', env: { ...process.env, ...env, DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: '127.0.0.1:8612', DALYCINEMA_DATA_DIR: data, DALYCINEMA_PLUGINS_HOME: 'true' } })
  await until(() => fetch(`${base}/api/health`).then(r => r.ok, () => false), 30_000, 'сервер поднялся')
}
/** Сколько секунд сервер останавливался. Код завершения должен быть 0. */
async function stop() {
  const from = Date.now()
  const done = new Promise(r => server.once('exit', r))
  server.kill('SIGTERM')
  const code = await Promise.race([done, sleep(20_000).then(() => 'не остановился')])
  if (code !== 0) { server.kill('SIGKILL'); throw new Error(`код завершения: ${code}`) }
  return (Date.now() - from) / 1000
}

let calls = 0
const puppets = stage(async ({ call, arg }, host) => {
  if (call !== 'search') throw Object.assign(new Error('не умею'), { code: 'unsupported' })
  calls++
  if (arg.words.includes('петля')) throw new Stop('l')
  // Сам сайт принял запрос и молчит
  if (arg.words.includes('тишина')) await host({ op: 'fetch', method: 'GET', url: `http://127.0.0.1:${port}/silence` })
  return []
})
const site = http.createServer(async (q, r) => {
  if (q.url === '/silence') return
  const chunks = []
  for await (const c of q) chunks.push(c)
  await puppets(q, r, Buffer.concat(chunks))
}).listen(0, '127.0.0.1')
await new Promise(r => site.once('listening', r))
const port = site.address().port

let failed = false
try {
  await start()
  const wasm = puppet({ key: `stop-${tag}`, name: `Зависший ${tag}`, version: '1.0.0', description: '', author: '', provides: ['indexer'], hosts: [`127.0.0.1:${port}`] }, port, 2)
  const offer = await (await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { authorization: `Bearer ${admin.token}` }, body: wasm })).json()
  plugin = (await admin('POST', '/api/admin/plugins', { token: offer.token })).json.id
  need((await admin('PATCH', `/api/admin/plugins/${plugin}`, { enabled: true, home: true })).status === 200, 'плагин поставлен')
  for (const [word, what] of [['тишина', 'сайт не отвечает плагину'], ['петля', 'плагин зациклился']]) {
    const had = calls
    const ask = admin('POST', `/api/admin/plugins/${plugin}/test`, { q: word }).catch(() => null)
    await until(() => calls > had, 10_000, 'вызов плагина')
    await sleep(300)
    const took = await stop()
    await ask
    need(took < 3, `${what} — сервер остановился за ${took.toFixed(1)} с`)
    await start()
  }
  // Страница с живым потоком открыта и сама не закроется
  const quit = new AbortController()
  await fetch(`${base}/api/releases/live?q=${encodeURIComponent('тишина')}`, { headers: { authorization: `Bearer ${admin.token}` }, signal: quit.signal })
  await sleep(500)
  const took = await stop()
  quit.abort()
  need(took < 8, `открыт живой поиск — сервер остановился за ${took.toFixed(1)} с`)
} catch (e) {
  failed = true
  console.error('✗', e.message)
} finally {
  if (server.exitCode !== null || server.signalCode) await start()
  if (plugin) await admin('DELETE', `/api/admin/plugins/${plugin}`)
  for (const f of undo) await f()
  await stop().catch(() => {})
  site.close()
  site.closeAllConnections()
  rmSync(data, { recursive: true, force: true })
}
process.exit(failed ? 1 : 0)
