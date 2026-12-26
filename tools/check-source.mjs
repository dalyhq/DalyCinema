#!/usr/bin/env node
// Источник на глазах: страницы показаны сразу, лучшая раздача получена заранее, темп подбирается под сайт, перемены на
// сайте замечены, а проверка в админке говорит, что спросили, что нашли и что не подошло. Без интернета: свой сайт и
// плагин-марионетка договора 4. Нужны psql, cargo и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
//   node tools/check-source.mjs [http://localhost:8500]
import { randomBytes } from 'node:crypto'
import http from 'node:http'
import { client, env, need, people, seed, sleep, sql, until } from './lab.mjs'
import { puppet, stage } from './puppet.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = randomBytes(3).toString('hex')
const SECRET = `ключ&${randomBytes(9).toString('hex')}`
const undo = []
const person = people(base, undo)
const listen = async (handler) => {
  const s = http.createServer(handler).listen(0, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return s.address().port
}
const lab = await seed(`Calm.Harbor.${tag}.2019.1080p.mkv`, [{ path: 'a.mkv', data: randomBytes(300_000) }])
undo.push(async () => lab.close())

// ─── Сайт и марионетка: у каждого свой порт, чтобы разговоры марионетки в темп сайта не попадали ───
let changed = false
let busy = 0
const hits = []
const got = { torrents: 0 }
const site = await listen(async (q, r) => {
  const u = new URL(q.url, 'http://x')
  if (u.pathname.startsWith('/t/')) { got.torrents++; await sleep(1200); return r.end(lab.torrent()) }
  hits.push(Date.now())
  if (busy > 0) { busy--; return r.writeHead(429, { 'retry-after': '1' }).end() }
  r.end('<p>страница</p>')
})
const here = `http://127.0.0.1:${site}`
let asked = []
const row = (title, n, more) => ({ title, link: `${here}/t/${n}?passkey=${encodeURIComponent(SECRET)}`, sizeBytes: 8e9 - n * 13e8, seeders: 50 - n, ...more })
const act = async ({ call, arg }, host) => {
  if (call !== 'search') throw Object.assign(new Error('не умею'), { code: 'unsupported' })
  const q = arg.words.join(' ')
  asked.push(q)
  const get = url => host({ op: 'fetch', method: 'GET', url: here + url })
  const n = Number(/^темп (\d+)/.exec(q)?.[1] ?? 0)
  for (let i = 0; i < n; i++) await get(`/page?${q.length}-${i}-${randomBytes(3).toString('hex')}`)
  if (n) return []
  await get(`/find?key=${encodeURIComponent(SECRET)}&r=${randomBytes(3).toString('hex')}`)
  if (changed || /ничего/.test(q)) return []
  const first = [row(`Calm Harbor ${tag} 2019 1080p WEB-DL Дубляж`, 1), row(`Calm Harbor ${tag} 2019 720p WEB-DL MVO`, 2)]
  await host({ op: 'found', list: first })
  await sleep(1500)
  const second = [row(`Calm Harbor ${tag} 2019 1080p BDRip MVO`, 3), row(`Другое кино ${tag} 2011 1080p`, 4), { title: `Calm Harbor ${tag} 2019 без ссылки`, seeders: 1 }]
  await host({ op: 'found', list: second })
  await sleep(1500)
  return [...first, ...second]
}
const puppets = stage(act)
const doll = await listen(async (q, r) => {
  const chunks = []
  for await (const c of q) chunks.push(c)
  puppets(q, r, Buffer.concat(chunks))
})
const about = { key: `source-${tag}`, name: 'Марионетка', version: '1.0.0', description: 'Проверка', author: 'DalyCinema', provides: ['indexer'], hosts: [`127.0.0.1:${doll}`, `127.0.0.1:${site}`],
  settings: [{ key: 'key', label: 'Ключ', kind: 'secret', required: true }] }

const api = await client(base)
const get = async path => (await api('GET', path)).json
const login = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'content-type': 'application/json', 'origin': env.DALYCINEMA_PUBLIC_URL }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
const cookie = login.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
/** События живого поиска и когда каждое пришло */
async function live(path) {
  const out = []
  const from = Date.now()
  const res = await fetch(base + path, { headers: { cookie, accept: 'text/event-stream' } })
  if (!res.ok) throw new Error(`${path}: ${res.status}`)
  let buf = ''
  for await (const chunk of res.body.pipeThrough(new TextDecoderStream())) {
    buf += chunk
    for (let i; (i = buf.indexOf('\n\n')) >= 0; buf = buf.slice(i + 2)) {
      const [event, data] = ['event', 'data'].map(k => new RegExp(`^${k}: ?(.*)$`, 'm').exec(buf.slice(0, i))?.[1])
      if (event) out.push({ event, data: JSON.parse(data), at: Date.now() - from })
    }
  }
  return out
}

let failed = false
try {
  const wasm = puppet(about, doll, 4)
  const offer = await (await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { cookie, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/wasm' }, body: wasm })).json()
  const p = (await api('POST', '/api/admin/plugins', { token: offer.token })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
  await api('PATCH', `/api/admin/plugins/${p.id}`, { home: true, enabled: true, values: { key: SECRET } })
  const source = async () => (await get('/api/admin/indexers')).find(i => i.pluginId === p.id)
  const { id } = await source()
  const titleId = sql(`INSERT INTO titles (kind, title, original_title, sort_title, year) VALUES ('movie', 'Тихая гавань ${tag}', 'Calm Harbor ${tag}', 'тихая гавань', 2019) RETURNING id;`).split('\n')[0]
  undo.push(async () => { sql(`DELETE FROM titles WHERE id = '${titleId}';`) })

  // ─── По частям ───
  for (const [name, path] of [['поиск по слову', `/api/releases/live?q=${encodeURIComponent(`Calm Harbor ${tag}`)}`], ['поиск для тайтла', `/api/titles/${titleId}/releases/live`]]) {
    const events = await live(path)
    const items = events.filter(e => e.event === 'items')
    const done = events.find(e => e.event === 'source')
    const all = items.flatMap(e => e.data.items)
    need(items.length >= 2 && items[0].at < done.at - 2000, `${name}: первая страница через ${items[0].at} мс, весь поиск — ${done.at} мс`)
    need(new Set(all.map(r => r.title)).size === new Set(all.map(r => r.id)).size && all.some(r => /BDRip/.test(r.title)), `${name}: раздача не меняет номер от страницы к странице`)
    need(!events.some(e => JSON.stringify(e).includes(SECRET.slice(-18))), `${name}: личного ключа в ответах нет`)
  }

  // ─── Лучшая раздача заранее ───
  await until(() => got.torrents === 1, 4000, 'лучшая раздача получена заранее')
  await sleep(1500)
  const again = await live(`/api/titles/${titleId}/releases/live`)
  const best = again.flatMap(e => e.data.items ?? []).find(r => r.id === again.at(-1).data.best)
  need(best?.title.includes('1080p'), `лучшая — ${best?.title}`)
  await sleep(1500)
  const before = got.torrents
  const t = Date.now()
  const inside = (await api('POST', '/api/downloads/inspect', { source: best.source })).json
  const ms = Date.now() - t
  need(inside.infoHash === lab.hash && got.torrents === before && ms < 600, `выбрали лучшую — она уже готова: ${ms} мс вместо 1200`)
  need(!sql('SELECT coalesce(string_agg(k::text, \' \'), \'\') FROM look_links k;').includes('passkey'), 'в базу личный ключ не попал')

  // ─── Проверка в админке ───
  const attempt = async body => (await api('POST', `/api/admin/indexers/${id}/try`, body)).json
  const report = await attempt({ q: `тихая гавань ${tag}` })
  need(report.ok && report.title?.id === titleId && report.good === 3, `название из каталога узнано, подошло ${report.good}`)
  // Разговоры самой марионетки с проверкой идут на другой порт
  const steps = report.steps.filter(s => s.url.startsWith(here))
  need(steps.length > 0 && steps.every(s => s.status === 200 && s.bytes > 0), `видно, что спросили у сайта: ${steps.length}`)
  need(!JSON.stringify(report).includes(SECRET.slice(-18)) && steps[0].url.includes('•••'), 'ключ в адресах скрыт')
  const why = Object.fromEntries(report.dropped.map(d => [d.title.replace(` ${tag}`, ''), d.why]))
  need(why['Calm Harbor 2019 без ссылки']?.includes('ни ссылки') && why['Другое кино 2011 1080p'], `причины отказа: ${JSON.stringify(why)}`)
  const free = await attempt({ q: `Calm Harbor ${tag} 2019` })
  need(free.ok && free.title === null && free.good >= 1, 'незнакомое название проверяется по самому запросу')
  need((await api('POST', `/api/admin/indexers/${id}/try`, { q: ' ' }).then(() => '', e => e.message)).includes('400'), 'пустой запрос — понятный отказ')
  const viewer = person('Мира', 'viewer')
  need((await viewer('POST', `/api/admin/indexers/${id}/try`, { q: 'а' })).status === 403, 'проверка — только администратору')

  // ─── Темп ───
  const gaps = () => hits.slice(1).map((h, i) => h - hits[i])
  const middle = list => [...list].sort((a, b) => a - b)[list.length >> 1]
  hits.length = 0
  await attempt({ q: 'темп 30' })
  const [slow, fast] = [middle(gaps().slice(0, 5)), middle(gaps().slice(-5))]
  need(fast < slow * 0.85 && fast >= 140, `сайт отвечает спокойно — пауза короче: ${slow} → ${fast} мс`)
  busy = 1
  hits.length = 0
  await attempt({ q: 'темп 6' })
  need(middle(gaps().slice(2)) >= 450, `сайт попросил реже — пауза длиннее: ${middle(gaps().slice(2))} мс`)

  // ─── Сайт изменился ───
  const ask = q => get(`/api/releases?q=${encodeURIComponent(q)}`)
  for (const n of [1, 2, 3]) await ask(`ничего ${n} ${tag}`)
  await sleep(6000)
  need(!(await source()).changedAt, 'редких названий сайт не нашёл — это не перемена: известное он по-прежнему находит')
  sql(`UPDATE indexers SET proved_at = NULL WHERE id = :'id';`, { id })
  changed = true
  for (const n of [4, 5, 6]) await ask(`ничего ${n} ${tag}`)
  await until(async () => (await source()).changedAt, 15_000, 'перемена на сайте замечена')
  need(true, 'перестал находить известное — отмечен')
  const notes = async as => (as ? (await as('GET', '/api/notifications')).json : await get('/api/notifications')).items.filter(n => n.href?.includes(p.id) || n.href === '/settings/plugins')
  const note = await until(async () => (await notes())[0], 5000, 'уведомление')
  need(note.href === `/admin/plugins/${p.id}` && !(await notes(viewer)).length, `администратору сказано, зрителю нет: «${note.title}» — ${note.text ?? note.body ?? ''}`)
  const line = (await get('/api/admin/overview')).attention.find(a => a.kind === 'changed')
  need(line?.text.includes('Марионетка') && line.link === `/admin/plugins/${p.id}`, `в обзоре: ${line?.text}`)
  changed = false
  await attempt({ q: `тихая гавань ${tag}` })
  need(!(await source()).changedAt && !(await get('/api/admin/overview')).attention.some(a => a.kind === 'changed'), 'снова находит — отметка снята')

  // Личный плагин — дело его хозяина
  sql(`UPDATE plugins SET owner_id = :'owner' WHERE id = :'id'; UPDATE indexers SET proved_at = NULL, proofs = jsonb_build_array(jsonb_build_object('q', jsonb_build_object('words', jsonb_build_array('маяк')), 'person', :'owner'::text)) WHERE plugin_id = :'id';`, { id: p.id, owner: viewer.id })
  undo.unshift(async () => { sql(`UPDATE plugins SET owner_id = NULL WHERE id = :'id';`, { id: p.id }) })
  sql(`UPDATE users SET roles = '{downloader}' WHERE id = :'id';`, { id: viewer.id })
  const had = (await notes()).length
  changed = true
  await viewer('PATCH', `/api/me/plugins/${p.id}`, { values: { key: SECRET } })
  for (const n of [7, 8, 9]) await viewer('GET', `/api/releases?q=${encodeURIComponent(`ничего ${n} ${tag}`)}`)
  const own = await until(async () => (await notes(viewer))[0], 15_000, 'уведомление хозяину')
  need(own.href === '/settings/plugins' && (await notes()).length === had, 'о личном плагине сказано хозяину, а не администратору')
}
catch (e) { failed = true; console.error('✗', e.message) }
for (const u of undo) await Promise.resolve().then(u).catch(e => { failed = true; console.error('✗ уборка:', e.message) })
process.exit(failed ? 1 : 0)
