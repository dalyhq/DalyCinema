#!/usr/bin/env node
// Быстрый просмотр карточки, трейлер без просмотра и настройка «Без спойлеров» на живом сервере, без интернета.
// Нужны медиатеки фильмов и сериалов, ffmpeg и psql. Всё созданное убирается.
//   node tools/check-glance.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { client, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const undo = []
const person = people(base, undo)
const tag = randomBytes(3).toString('hex')
const clip = (to, seconds, color) => execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `color=${color}:s=320x180:r=12:d=${seconds}`, '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', to])

let failed = false
try {
  const api = await client(base)
  const get = async p => (await api('GET', p)).json
  const libs = await get('/api/admin/libraries')
  const [series, movies] = ['series', 'movies'].map(k => libs.find(l => l.kind === k))
  need(series && movies, 'есть медиатеки сериалов и фильмов')

  const film = join(movies.path, `Demo Lantern (2021) [${tag}]`)
  const plain = join(movies.path, `Demo Meadow (2021) [${tag}]`)
  const show = join(series.path, `Demo Orchard (2024) [${tag}]`)
  for (const d of [film, plain, show]) { undo.push(async () => rmSync(d, { recursive: true, force: true })); mkdirSync(d) }
  clip(join(film, 'Demo Lantern (2021).mp4'), 40, 'navy')
  clip(join(film, 'Demo Lantern (2021)-trailer.mp4'), 6, 'teal')
  writeFileSync(join(film, 'movie.nfo'), '<movie><title>Demo Lantern</title><plot>Проверка.</plot><year>2021</year><mpaa>18+</mpaa></movie>')
  clip(join(plain, 'Demo Meadow (2021).mp4'), 41, 'olive')
  for (const n of [1, 2]) clip(join(show, `Demo Orchard - S01E0${n}.mp4`), 42 + n, 'maroon')
  const from = Date.now()
  for (const l of [series, movies]) await api('POST', `/api/admin/libraries/${l.id}/scan`)
  await until(async () => (await get('/api/admin/libraries')).filter(l => [series.id, movies.id].includes(l.id)).every(l => Date.parse(l.lastScanAt) > from), 30_000, 'медиатеки просмотрены')
  const find = async (q) => {
    const id = (await until(async () => (await get(`/api/titles?q=${encodeURIComponent(q)}`)).items[0], 15_000, q)).id
    undo.unshift(() => api('DELETE', `/api/admin/titles/${id}`))
    return id
  }
  const [lantern, meadow, orchard] = [await find('Demo Lantern'), await find('Demo Meadow'), await find('Demo Orchard')]

  // ─── Быстрый просмотр ───
  const anya = person('Проверка: Аня', 'viewer')
  const glance = async (id, who = anya) => (await who('GET', `/api/titles/${id}/glance`)).json
  const g = await until(async () => { const x = await glance(lantern); return x.trailer?.durationMs && x.card.ageRating && x }, 30_000, 'трейлер разобран')
  need(g.card.id === lantern && g.card.title === 'Demo Lantern' && g.card.inList === false && g.target.titleId === lantern && g.target.state === 'start', 'карточка и что включит кнопка')
  need(/^\/api\/trailers\/[0-9a-f-]{36}$/.test(g.trailer.url) && Math.abs(g.trailer.durationMs - 6000) < 500, 'трейлер — свой файл')
  need((await glance(meadow)).trailer === null, 'нет трейлера — так и сказано')
  const s = await until(async () => { const x = await glance(orchard); return x.target && x }, 15_000, 'серии')
  need(s.target.season === 1 && s.target.episode === 1 && s.trailer === null, 'у сериала — первая серия')
  await anya('PUT', `/api/titles/${orchard}/watched`, { watched: true, episodeId: s.target.episodeId })
  need((await glance(orchard)).target.episode === 2, 'после неё — вторая')
  need((await anya('GET', `/api/titles/${randomBytes(16).toString('hex').replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, '$1-$2-$3-$4-$5')}/glance`)).status === 404, 'неизвестный тайтл — 404')

  // ─── Трейлер отдаётся, но просмотром не считается ───
  const bytes = readFileSync(join(film, 'Demo Lantern (2021)-trailer.mp4'))
  const load = (url, headers = {}) => fetch(base + url, { headers })
  const mine = { authorization: `Bearer ${anya.token}` }
  const part = await load(g.trailer.url, { ...mine, range: 'bytes=10-19' })
  need(part.status === 206 && part.headers.get('content-type') === 'video/mp4' && Buffer.from(await part.arrayBuffer()).equals(bytes.subarray(10, 20)), 'перемотка: отдан нужный кусок')
  const cookie = await load(g.trailer.url, { cookie: `dc_session=${anya.token}` })
  need(cookie.status === 200 && Buffer.from(await cookie.arrayBuffer()).equals(bytes), 'и целиком — по cookie, как просят браузер и приложения')
  need((await load(g.trailer.url)).status === 401 && (await load(`/api/titles/${lantern}/glance`)).status === 401, 'без входа — 401')
  const main = sql(`SELECT id FROM files WHERE title_id = :'t' AND kind = 'video';`, { t: lantern })
  need((await load(`/api/trailers/${main}`, mine)).status === 404, 'сам фильм так не забрать')
  need(sql(`SELECT count(*) FROM watch_state WHERE user_id = :'u' AND title_id = :'t';`, { u: anya.id, t: lantern }) === '0' && !(await get('/api/admin/overview')).playing.length, 'ни отметки, ни места в плеере трейлер не занял')
  const shut = async (limits, what) => {
    await api('PATCH', `/api/admin/users/${anya.id}`, limits)
    need((await load(g.trailer.url, mine)).status === 404 && (await anya('GET', `/api/titles/${lantern}/glance`)).status === 404, what)
  }
  await shut({ maxAge: 12 }, 'старше возраста зрителя — не видно')
  await shut({ maxAge: null, libraryIds: [series.id] }, 'в закрытой медиатеке — тоже')
  await api('PATCH', `/api/admin/users/${anya.id}`, { libraryIds: null })
  need((await load(g.trailer.url, mine)).status === 200, 'ограничение сняли — снова видно')

  // ─── «Без спойлеров» ───
  const settings = async () => (await anya('GET', '/api/me')).json.settings
  need((await settings()).noSpoilers === false, 'по умолчанию выключено')
  const on = (await anya('PATCH', '/api/me/settings', { noSpoilers: true })).json
  need(on.noSpoilers === true && on.autoplayNext === true && (await settings()).noSpoilers === true, 'включилось и сохранилось, остальное на месте')
  await anya('PATCH', '/api/me/settings', { autoplayNext: false })
  need((await settings()).noSpoilers === true, 'другая настройка его не сбивает')
  need((await anya('PATCH', '/api/me/settings', { noSpoilers: 'да' })).status >= 400 && (await settings()).noSpoilers === true, 'неверное не принимается')
  const vera = person('Проверка: Вера', 'viewer')
  need((await vera('GET', '/api/me')).json.settings.noSpoilers === false, 'у каждого — своё')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(e => { failed = true; console.error('✗ уборка:', e.message) })
process.exit(failed ? 1 : 0)
