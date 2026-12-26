#!/usr/bin/env node
// Журнал передачи: отчёты плеера и работа сервера попадают в базу, виновник назван верно, чужие просмотры закрыты.
// Нужны медиатека фильмов, ffmpeg и psql; нет фильмов — берёт свой ролик. Всё созданное убирается.
//   node tools/check-flow.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { client, need, people, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const undo = []
const person = people(base, undo)
const CAPS = { platform: 'web', video: ['h264', 'hevc', 'av1'], audio: ['aac'], containers: [], hdr: false, maxHeight: null, maxChannels: 2, ass: false }
const fine = { ms: 10000, playedMs: 10000, frames: 240, dropped: 0, shown: 238, screenHz: 60, freezeMs: 10, aheadMs: 30000, stalls: 0, stallMs: 0, seeks: 0, netBps: 5e7, rate: 1, driftMs: 12, hidden: false, error: null }

let failed = false
try {
  const api = await client(base)
  const [viewer, admin] = [person('Зритель', 'viewer'), person('Хозяин', 'admin')]
  const film = async () => (await api('GET', '/api/titles?kind=movie&limit=1')).json.items[0]
  let title = await film()
  if (!title) {
    // Пустой сервер: кладём свой ролик
    const lib = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'movies')
    const dir = join(lib.path, 'Demo Flow (2020)')
    mkdirSync(dir, { recursive: true })
    undo.push(async () => { rmSync(dir, { recursive: true, force: true }); await api('POST', `/api/admin/libraries/${lib.id}/scan`) })
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=24:d=60', '-f', 'lavfi', '-i', 'sine=d=60', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', join(dir, 'Demo Flow (2020).mkv')])
    await api('POST', `/api/admin/libraries/${lib.id}/scan`)
    title = await until(film, 30_000, 'ролик в медиатеке')
  }
  const start = async () => (await viewer('POST', '/api/playback', { titleId: title.id, caps: CAPS })).json
  const s = await start()
  const say = (id, health, more = {}) => viewer('POST', `/api/playback/${id}/progress`, { positionMs: 5000, state: 'playing', health, ...more })
  const seen = async (id, ok = () => true) => until(async () => { const r = await admin('GET', `/api/admin/flow/${id}`); return r.status === 200 && ok(r.json) ? r.json : null }, 15000, 'запись появилась')

  // ─── Сервер пишет своё ───
  const list = await (await fetch(new URL(s.url, base))).text()
  const media = list.match(/^[^#].*$/m)[0]
  const lane = new URL(media, new URL(s.url, base))
  const part = new URL((await (await fetch(lane)).text()).match(/^[^#].*$/m)[0], lane)
  const got = Buffer.from(await (await fetch(part)).arrayBuffer())
  need(got.length > 1000, 'кусок видео получен')
  need((await say(s.id, fine, { about: { ua: 'Проверка', gpu: 'Видеокарта', deep: { a: 1 } } })).status === 204, 'гладкий отрезок — ответ пустой')
  let d = await seen(s.id, x => x.flow.about)
  need(d.flow.smooth === 1 && !Object.keys(d.flow.trouble).length && d.flow.way.fps > 0 && d.flow.about.gpu === 'Видеокарта' && !d.flow.about.deep, 'сеанс записан: способ, устройство, гладко')
  const first = d.lines.find(l => l.health)
  need(first.served.parts >= 1 && first.served.bytes >= got.length && first.trouble === null, 'рядом — сколько отдал сервер')

  // ─── Виновник ───
  const stuck = { ...fine, shown: 30 }
  const said = []
  for (let i = 0; i < 4; i++) { const r = await say(s.id, stuck); said.push(r.status === 204 ? null : r.json.trouble) }
  need(JSON.stringify(said) === JSON.stringify([null, null, 'screen', null]), 'слайд-шоу без пропущенных кадров: подсказка один раз, на третьем отрезке')
  await say(s.id, { ...fine, dropped: 120 }); await say(s.id, { ...fine, playedMs: 6000, stalls: 1, stallMs: 4000 }); await say(s.id, { ...fine, seeks: 5 }); await say(s.id, { ...stuck, hidden: true })
  d = await seen(s.id, x => x.flow.trouble.jumps)
  need(JSON.stringify(Object.entries(d.flow.trouble).sort()) === JSON.stringify([['decode', 1], ['jumps', 1], ['net', 1], ['screen', 4]]), 'раскодирование, сеть и перемотки различаются; свёрнутая вкладка не в счёт')
  need((await say(s.id, { ms: 'много' })).status >= 400 && (await say(s.id, { ...fine, shown: 1e300, error: 'я'.repeat(5000) })).status === 204, 'мусор отвергнут, крайности обрезаны')
  need((await viewer('POST', `/api/playback/${s.id}/progress`, { positionMs: 6000, state: 'playing' })).status === 204, 'отчёт без журнала по-прежнему принят')

  // ─── С кем смотрели: для итогов года ───
  const beside = () => sql(`SELECT coalesce(string_agg(DISTINCT p::text, ','), '') FROM watch_log, unnest(beside) p WHERE user_id = :'id';`, { id: viewer.id })
  need(beside() === '', 'смотрел один — рядом никого')
  const room = (await viewer('POST', '/api/rooms', { titleId: title.id })).json
  const sit = who => new Promise((ok, no) => { const ws = new WebSocket(`${base.replace('http', 'ws')}/api/rooms/${room.id}/live`, { headers: { authorization: `Bearer ${who.token}` } }); ws.addEventListener('open', () => ok(ws)); ws.addEventListener('error', () => no(new Error('связь с комнатой не открылась'))) })
  const seats = [await sit(viewer), await sit(admin)]
  await until(async () => { await say(s.id, fine); return beside() === admin.id }, 5000, 'соседа по комнате запомнили')
  need(true, 'смотрели вместе — в журнале тот, кто был рядом, а сам человек — нет')
  seats.forEach(w => w.close()); await sleep(200); await say(s.id, fine)
  need(beside() === admin.id, 'разошлись — вечер вместе остаётся вечером вместе')

  // ─── Конец и список ───
  await viewer('POST', `/api/playback/${s.id}/stop`, { positionMs: 7000, health: fine })
  d = await seen(s.id, x => x.lines.some(l => l.note === 'closed'))
  need(d.lines[0].note === 'closed' && d.lines.every(l => !l.health?.error || l.health.error.length <= 300), 'конец просмотра записан последним')
  const quiet = await start()
  await say(quiet.id, fine); await seen(quiet.id)
  const ids = async q => (await admin('GET', `/api/admin/flow?user=${viewer.id}${q}`)).json.items.map(f => f.id)
  need((await ids('')).includes(quiet.id) && JSON.stringify(await ids('&bad=true')) === JSON.stringify([s.id]), 'список: все и только с рывками')
  need((await viewer('GET', '/api/admin/flow')).status === 403 && (await viewer('GET', `/api/admin/flow/${s.id}`)).status === 403, 'зрителю журнал закрыт')

  // ─── Кто что смотрит ───
  const was = (await api('GET', '/api/admin/settings')).json.adminsSeeHistory
  undo.push(() => api('PATCH', '/api/admin/settings', { adminsSeeHistory: was }))
  await api('PATCH', '/api/admin/settings', { adminsSeeHistory: false })
  need((await seen(s.id)).flow.title === null, 'история скрыта — название в журнале не видно')
  await api('PATCH', '/api/admin/settings', { adminsSeeHistory: true })
  need((await seen(s.id)).flow.title === title.title, 'история открыта — название видно')
  sql(`DELETE FROM users WHERE id = :'id'`, { id: viewer.id }); await sleep(100)
  need((await admin('GET', `/api/admin/flow/${s.id}`)).status === 404, 'человека удалили — его журнала нет')
}
catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo.reverse()) try { await f() } catch (e) { console.error('уборка:', e.message) }
process.exit(failed ? 1 : 0)
