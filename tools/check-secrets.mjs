#!/usr/bin/env node
// Секреты прежних версий: кладём их в базу открыто, запускаем сервер ещё раз и смотрим, что он их зашифровал и всё ещё ими пользуется.
// Второй сервер проверка поднимает сама рядом с работающим, поэтому база нужна отдельная, не рабочая.
//   node tools/check-secrets.mjs http://localhost:8611 путь/к/dalycinema
import { spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, sleep, sql } from './lab.mjs'

const [base = 'http://localhost:8611', bin = 'target/debug/dalycinema'] = process.argv.slice(2)
const KEY = `key-${randomBytes(9).toString('hex')}`, COOKIE = `sid=${randomBytes(9).toString('hex')}`, HOOK = randomBytes(9).toString('hex'), TMDB = `tmdb-${randomBytes(9).toString('hex')}`
const seen = []
const site = http.createServer((q, r) => { seen.push({ url: q.url, cookie: q.headers.cookie }); r.end('<rss version="2.0"><channel></channel></rss>') }).listen(0, '127.0.0.1')
await new Promise(r => site.once('listening', r))
const at = `http://127.0.0.1:${site.address().port}`
const port = Number(new URL(base).port) + 1, second = `http://localhost:${port}`
const data = mkdtempSync(join(tmpdir(), 'dalycinema-'))
let child
const api = await client(base)
const one = (await api('POST', '/api/admin/indexers', { name: 'Старый ключ', kind: 'torznab', url: `${at}/api` })).json
const two = (await api('POST', '/api/admin/indexers', { name: 'Старая cookie', kind: 'rss', url: `${at}/rss?q={q}`, config: { fields: {} } })).json
const hook = (await api('POST', '/api/admin/webhooks', { name: 'Старый', url: 'https://hooks.example/x', format: 'json', events: ['episode'] })).json
const before = sql('SELECT data->>\'tmdbKey\' FROM server_settings;', {})
try {
  sql(`UPDATE indexers SET api_key = :'k' WHERE id = :'a'; UPDATE indexers SET cookie = :'c' WHERE id = :'b'; UPDATE webhooks SET url = 'https://hooks.example/' || :'h' WHERE id = :'w';
    UPDATE server_settings SET data = jsonb_set(data, '{tmdbKey}', to_jsonb(:'t'::text));`, { k: KEY, a: one.id, c: COOKIE, b: two.id, h: HOOK, w: hook.id, t: TMDB })
  child = spawn(bin, { env: { ...process.env, ...env, DALYCINEMA_LISTEN: `127.0.0.1:${port}`, DALYCINEMA_DATA_DIR: data }, stdio: ['ignore', 'pipe', 'pipe'] })
  let log = ''
  child.stdout.on('data', d => { log += d }); child.stderr.on('data', d => { log += d })
  for (let i = 0; i < 80 && !(await fetch(`${second}/api/health`).then(r => r.ok, () => false)); i++) await sleep(150)
  const raw = sql('SELECT coalesce(string_agg(coalesce(api_key, \'\') || coalesce(cookie, \'\'), \' \'), \'\') FROM indexers; SELECT string_agg(url, \' \') FROM webhooks; SELECT data FROM server_settings;', {})
  need(![KEY, COOKIE, HOOK, TMDB].some(s => raw.includes(s)) && raw.includes('v1.'), 'в базе ни одного открытого секрета')
  need(![KEY, COOKIE, HOOK, TMDB].some(s => log.includes(s)), 'в журнале их тоже нет')
  const all = (await api('GET', '/api/admin/indexers')).json
  need(all.find(i => i.id === one.id).hasKey && all.find(i => i.id === two.id).hasCookie, 'ключ и cookie на месте')
  await api('POST', `/api/admin/indexers/${one.id}/test`); await api('POST', `/api/admin/indexers/${two.id}/test`)
  need(seen.some(s => s.url.includes(KEY)) && seen.some(s => s.cookie === COOKIE), 'источники получают прежние ключ и cookie')
  need((await api('GET', '/api/admin/webhooks')).json.find(w => w.id === hook.id).url === 'hooks.example', 'вебхук помнит свой адрес')
  need((await api('GET', '/api/admin/settings')).json.tmdbConfigured, 'ключ TMDB на месте')
  await api('PATCH', '/api/admin/settings', { serverName: 'DalyCinema', gifKey: 'gif-secret-1' })
  need(sql('SELECT data->>\'gifKey\' FROM server_settings;', {}).startsWith('v1.'), 'ключ гифок ложится в базу зашифрованным')
  await api('PATCH', '/api/admin/settings', { gifKey: null })
  const now = sql('SELECT data->>\'tmdbKey\' FROM server_settings;', {})
  need(now.startsWith('v1.') && (await api('GET', '/api/admin/settings')).json.tmdbConfigured, 'правка других настроек ключ не трогает')
  await api('PATCH', `/api/admin/indexers/${one.id}`, { apiKey: '' })
  need(!(await api('GET', '/api/admin/indexers')).json.find(i => i.id === one.id).hasKey, 'пустая строка убирает ключ')
} finally {
  child?.kill()
  rmSync(data, { recursive: true, force: true })
  for (const p of [`indexers/${one.id}`, `indexers/${two.id}`, `webhooks/${hook.id}`]) await api('DELETE', `/api/admin/${p}`)
  sql(`UPDATE server_settings SET data = jsonb_set(data, '{tmdbKey}', coalesce(to_jsonb(nullif(:'t', '')), 'null'));`, { t: before.trim() })
  site.close(); site.closeAllConnections()
}
console.log('✓ секреты прежних версий зашифрованы и работают')
