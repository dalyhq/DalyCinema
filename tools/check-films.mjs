#!/usr/bin/env node
// Раздел «Фильмы» на живом сервере, без интернета: что уже вышло в хорошем качестве, что пока только в кино, «Сообщить,
// когда выйдет», саги по порядку и выбор по длине. Все тайтлы и люди вымышлены.
// Нужны psql и сервер, которому DALYCINEMA_TMDB_URL указывает на свободный порт 127.0.0.1: на нём проверка и отвечает за TMDB.
// Наполняет базу и меняет ключ TMDB, поэтому только на отдельной базе.
//   node tools/check-films.mjs [http://localhost:8500]
import { randomBytes } from 'node:crypto'
import http from 'node:http'
import { client, env, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const at = env.DALYCINEMA_TMDB_URL && new URL(env.DALYCINEMA_TMDB_URL)
if (at?.hostname !== '127.0.0.1') throw new Error('DALYCINEMA_TMDB_URL должен указывать на свободный порт 127.0.0.1')
// Только буквы: цифру в названии поиск раздач счёл бы номером части
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const N = 700_000 + randomBytes(2).readUInt16BE() * 100
const day = n => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10)

// ─── TMDB ───
const films = new Map()
/** cinema и home — через сколько дней; home: null — не объявлен. */
const film = (n, title, cinema, home = null, more = {}) => { const f = { id: N + n, title: `${title} ${tag}`, cinema, home, runtime: 100, age: '12', popularity: 500 - n, ...more }; films.set(f.id, f); return f }
const pier = film(1, 'Соляной причал', -70, -5)
const ferry = film(2, 'Последний паром', -20)
const hush = film(3, 'Тихая высота', -30, 10)
const reel = film(4, 'Старая плёнка', -200)
const storm = film(5, 'Завтрашний шторм', 30, 90)
const adult = film(6, 'Подвал без окон', -10, null, { age: '18' })
const lone = film(7, 'Одинокий маяк', -15)
for (let i = 0; i < 5; i++) { film(10 + i, `Вышедший ${i}`, -80, -3 - i); film(20 + i, `Прокатный ${i}`, -8 - i) }
for (let i = 0; i < 5; i++) { film(30 + i, `Короткий ${i}`, -2000, -1900, { runtime: 80 }); film(40 + i, `Долгий ${i}`, -2000, -1900, { runtime: 170 }) }
const saga = [-3000, -2200, -1500, -900, 200].map((d, i) => film(50 + i, `Северный ветер ${i + 1}`, d, d > 0 ? null : d + 90, { saga: true }))
const brief = f => ({ id: f.id, title: f.title, original_title: f.title, release_date: day(f.cinema), overview: 'Описание.', poster_path: `/p${f.id}.jpg`, backdrop_path: `/b${f.id}.jpg`, vote_average: 7, vote_count: 900, popularity: f.popularity, genre_ids: [18], adult: false })
const dates = f => ({ results: [
  { iso_3166_1: 'US', release_dates: [{ type: 1, release_date: `${day(f.cinema - 40)}T00:00:00.000Z` }, { type: 3, release_date: `${day(f.cinema)}T00:00:00.000Z`, certification: '' }] },
  { iso_3166_1: 'DE', release_dates: [{ type: 3, release_date: `${day(f.cinema + 5)}T00:00:00.000Z`, certification: f.age }, ...(f.home === null ? [] : [{ type: 5, release_date: `${day(f.home + 20)}T00:00:00.000Z` }, { type: 4, release_date: `${day(f.home)}T00:00:00.000Z` }])] },
] })
const asked = []
let down = false
const tmdb = http.createServer((q, r) => {
  const u = new URL(q.url, 'http://x')
  const path = u.pathname.slice(at.pathname.replace(/\/$/, '').length)
  asked.push(path)
  const say = (v, status = 200) => r.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(v))
  if (down) return say({ status_message: 'отдыхаем' }, 503)
  const page = list => say({ page: 1, total_pages: 1, total_results: list.length, results: list.map(brief) })
  const all = [...films.values()].filter(f => !f.saga)
  const get = k => u.searchParams.get(k)
  if (path === '/discover/movie') {
    const between = (d, k) => (!get(`${k}.gte`) || day(d) >= get(`${k}.gte`)) && (!get(`${k}.lte`) || day(d) <= get(`${k}.lte`))
    const types = get('with_release_type') ?? ''
    return page(all.filter(f => between(f.cinema, 'primary_release_date') && (!types.includes('4') || (f.home !== null && between(f.home, 'release_date')))
      && (!get('with_runtime.gte') || f.runtime >= Number(get('with_runtime.gte'))) && (!get('with_runtime.lte') || f.runtime <= Number(get('with_runtime.lte')))))
  }
  if (path.startsWith('/collection/')) return say({ id: N, name: `Северный ветер ${tag} (Коллекция)`, parts: saga.toReversed().map(brief) })
  const one = films.get(Number(/^\/movie\/(\d+)/.exec(path)?.[1]))
  if (path.endsWith('/release_dates')) return one ? say({ id: one.id, ...dates(one) }) : say({}, 404)
  if (/^\/movie\/\d+$/.test(path)) return one ? say({ ...brief(one), genres: [{ id: 18, name: 'Драма' }], runtime: one.runtime, status: 'Released', release_dates: dates(one), credits: { cast: [], crew: [] }, videos: { results: [] }, images: {}, external_ids: {}, keywords: { keywords: [] }, alternative_titles: { titles: [] }, belongs_to_collection: null }) : say({}, 404)
  if (path.startsWith('/genre')) return say({ genres: [{ id: 18, name: 'Драма' }] })
  page([])
}).listen(Number(at.port), '127.0.0.1')
await new Promise((r, no) => tmdb.once('listening', r).once('error', no))

// ─── Источник раздач ───
const shelf = []
const torznab = http.createServer((q, r) => {
  r.setHeader('content-type', 'application/xml')
  if (new URL(q.url, 'http://x').searchParams.get('t') === 'caps') return r.end('<caps><server title="Проверка"/><searching><search available="yes" supportedParams="q"/></searching></caps>')
  const item = x => `<item><title>${x.title}</title><size>4000000000</size><enclosure url="http://127.0.0.1:9/${encodeURIComponent(x.title)}" length="4000000000" type="application/x-bittorrent"/><torznab:attr name="seeders" value="${x.seeders}"/><torznab:attr name="peers" value="${x.seeders}"/></item>`
  r.end(`<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>${shelf.map(item).join('')}</channel></rss>`)
}).listen(0, '127.0.0.1')
await new Promise(r => torznab.once('listening', r))

const undo = [async () => { for (const s of [tmdb, torznab]) { s.close(); s.closeAllConnections() } }]
let failed = false
try {
  const api = await client(base)
  const person = people(base, undo)
  const [viewer, other, kid, finder] = [person(`Зритель ${tag}`, 'viewer'), person(`Сосед ${tag}`, 'viewer'), person(`Ребёнок ${tag}`, 'viewer'), person(`Искатель ${tag}`, 'viewer,downloader')]
  sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: kid.id })
  const ok = async (as, method, path, body) => { const r = await as(method, path, body); if (r.status >= 300) throw new Error(`${method} ${path}: ${r.status} ${r.text}`); return r.json }
  const get = (path, as = viewer) => ok(as, 'GET', path)
  const names = list => list.map(d => d.title)
  const page = async (id, as) => names((await get(`/api/explore/${id}?section=movies`, as)).items)
  const run = async () => {
    const last = async () => (await api('GET', '/api/admin/schedule')).json.find(t => t.key === 'premieres')
    const was = (await last()).last?.at ?? (await last()).lastAt ?? JSON.stringify(await last())
    await api('POST', '/api/admin/schedule/premieres/run')
    await until(async () => { const l = await last(); return !l.running && (l.last?.at ?? l.lastAt ?? JSON.stringify(l)) !== was }, 20_000, 'дело «Выход фильмов»')
  }
  await api('PATCH', '/api/admin/settings', { tmdbKey: `проверка-${tag}` })

  // ─── Что вышло, а что нет ───
  await run()
  const [out, cinema] = [await page('movies-out'), await page('movies-cinema')]
  need(out.includes(pier.title) && !out.includes(ferry.title) && !out.includes(hush.title) && !out.includes(reel.title), 'в хорошем качестве — только с наступившим днём выпуска')
  need([ferry, hush, adult, lone].every(f => cinema.includes(f.title)) && ![pier, storm, reel].some(f => cinema.includes(f.title)), 'только в кино — идущие, без вышедших, будущих и старых')
  need(!(await page('movies-cinema', kid)).includes(adult.title) && (await page('movies-cinema', kid)).includes(ferry.title), 'взрослое ребёнку не показывают')
  const checks = () => asked.filter(p => p.endsWith('/release_dates')).length
  const before = checks()
  await run()
  need(before > 0 && checks() === before, `второй проход дни не переспрашивает: было ${before}, осталось столько же`)

  const tab = await get('/api/explore?section=movies')
  const ids = tab.shelves.map(s => s.id)
  need(ids.includes('movies-out') && ids.includes('movies-cinema') && !ids.includes('movies-now') && !ids.includes('evening'), 'полки раздела: вышедшее и прокат вместо общих новинок')
  const card = tab.shelves.find(s => s.id === 'movies-cinema').items.find(d => d.id === hush.id)
  need(card.premiere.showing && card.premiere.home === day(10) && card.premiere.cinema === day(-30) && !card.premiere.waiting, 'на карточке — когда ждать')
  need(tab.shelves.find(s => s.id === 'movies-out').items.every(d => !d.premiere), 'у вышедших колокольчика нет')

  // ─── По времени ───
  const length = tab.shelves.find(s => s.id === 'movies-short')
  need(length.choices.map(c => c.id).join() === 'movies-short,movies-long' && !ids.includes('movies-long'), 'по времени — одна полка с переключателем')
  need(names(length.items).every(n => n.startsWith('Короткий')) && (await page('movies-long')).every(n => n.startsWith('Долгий')), 'до полутора часов и длиннее двух с половиной')

  // ─── Сообщить, когда выйдет ───
  const adopt = async (f, as = viewer) => (await ok(as, 'POST', '/api/discover', { provider: 'tmdb', id: f.id, kind: 'movie', anime: false })).id
  const wait = (id, as = viewer, method = 'PUT') => as(method, `/api/titles/${id}/wait`)
  const T = { hush: await adopt(hush), ferry: await adopt(ferry), pier: await adopt(pier), lone: await adopt(lone) }
  for (const id of Object.values(T)) undo.unshift(() => api('DELETE', `/api/admin/titles/${id}`))
  need((await get(`/api/titles/${T.hush}`)).premiere.home === day(10) && (await get(`/api/titles/${T.pier}`)).premiere === null, 'на странице фильма — то же самое')
  need((await wait(T.pier)).status === 400, 'о вышедшем сообщать нечего')
  for (const [id, as] of [[T.hush, viewer], [T.hush, viewer], [T.hush, other], [T.ferry, finder], [T.ferry, viewer], [T.lone, other]]) if ((await wait(id, as)).status !== 204) throw new Error('не удалось попросить')
  need((await get(`/api/titles/${T.hush}`)).premiere.waiting && !(await get(`/api/titles/${T.hush}`, finder)).premiere.waiting, 'просьба у каждого своя, вторая ничего не меняет')
  need((await wait(T.ferry, viewer, 'DELETE')).status === 204 && !(await get(`/api/titles/${T.ferry}`)).premiere.waiting, 'передумать можно')
  const news = async as => (await get('/api/notifications', as)).items.filter(n => n.title.includes(tag) || n.text.includes(tag))
  await run()
  need((await news(viewer)).length === 0, 'пока не вышло — тишина')

  hush.home = -1
  sql(`UPDATE premieres SET checked_at = now() - interval '1 day' WHERE tmdb_id = :id;`, { id: hush.id })
  await run()
  const told = await news(viewer)
  need(told.length === 1 && told[0].kind === 'released' && told[0].href === `/title/${T.hush}` && told[0].text.includes('хорошем качестве'), 'вышел — пришло уведомление')
  need((await news(other)).length === 1 && (await news(finder)).length === 0, 'всем, кто просил, и никому больше')
  await run()
  need((await news(viewer)).length === 1, 'второй раз не сообщаем')
  need(sql('SELECT count(*) FROM downloads;') === '0' && sql(`SELECT count(*) FROM follows WHERE title_id = :'id';`, { id: T.hush }) === '0', 'ничего не скачалось и слежение не включилось')
  need((await page('movies-out')).includes(hush.title) && !(await page('movies-cinema')).includes(hush.title), 'фильм перешёл на другую полку')

  // ─── То, что уже известно из раздач ───
  // Ответ источника помнится, поэтому новое приносит новый источник
  const source = async (n) => {
    const x = (await api('POST', '/api/admin/indexers', { name: `Проверка ${tag} ${n}`, kind: 'torznab', url: `http://127.0.0.1:${torznab.address().port}/api`, apiKey: 'x' })).json
    undo.unshift(() => api('DELETE', `/api/admin/indexers/${x.id}`))
  }
  await source(1)
  const year = day(ferry.cinema).slice(0, 4)
  shelf.push({ title: `${ferry.title} (${year}) CAMRip 1080p`, seeders: 90 })
  const found = await get(`/api/titles/${T.ferry}/releases`, finder)
  need(found.items.map(i => i.rip).join() === 'CAM' && (await get(`/api/titles/${T.ferry}`)).premiere, 'снятое с экрана выпуском не считается')
  shelf.push({ title: `${ferry.title} (${year}) WEB-DL 1080p`, seeders: 12 })
  await source(2)
  await get(`/api/titles/${T.ferry}/releases`, finder)
  need(!(await get(`/api/titles/${T.ferry}`)).premiere && (await news(finder)).filter(n => n.kind === 'released').length === 1 && (await page('movies-out')).includes(ferry.title), 'хорошая раздача при обычном поиске — фильм вышел')

  // ─── Файл появился раньше ───
  const lib = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'movies').id
  const file = (title, source = 'WEB-DL') => sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms, guess) VALUES (:'lib', '/нет/' || :'title' || :'source' || '.mkv', 'video', 1, now(), 'matched', :'title', 6000000, jsonb_build_object('source', :'source'));`, { lib, title, source })
  file(T.lone, 'CAM')
  await run()
  need((await news(other)).length === 1, 'запись с экрана на сервере ожидания не кончает')
  file(T.lone)
  await run()
  need((await news(other)).some(n => n.kind === 'available') && !(await get(`/api/titles/${T.lone}`)).premiere, 'хорошая запись на сервере — «можно смотреть»')

  // ─── Саги ───
  const fr = sql(`INSERT INTO franchises (key, name) VALUES (:'key', :'name') RETURNING id;`, { key: `tmdb:${N}`, name: `Северный ветер ${tag} (Коллекция)` })
  undo.unshift(async () => { sql(`DELETE FROM franchises WHERE id = :'fr';`, { fr }) })
  const parts = saga.slice(0, 3).map((f, i) => sql(`INSERT INTO titles (kind, title, search_names, year, release_date, tmdb_id, franchise_id, franchise_order, age_rating, runtime_ms, metadata_at) VALUES ('movie', :'title', ARRAY[lower(:'title')], left(:'date', 4)::int, :'date', :id, :'fr', :n, '12+', 6000000, now()) RETURNING id;`, { title: f.title, date: day(f.cinema), id: f.id, fr, n: i + 1 }))
  for (const id of parts) { file(id); undo.unshift(() => api('DELETE', `/api/admin/titles/${id}`)) }
  const sagas = async as => (await get('/api/explore?section=movies', as)).sagas.filter(s => s.id === fr)
  let [s] = await sagas()
  need(s.name === `Северный ветер ${tag}` && s.total === 4 && s.watched === 0 && s.next.item.titleId === parts[0], 'сага на сервере: четыре вышедшие части, начинать с первой')
  await ok(viewer, 'PUT', `/api/titles/${parts[0]}/watched`, { watched: true })
  await ok(viewer, 'PUT', `/api/titles/${parts[1]}/watched`, { watched: true })
  ;[s] = await sagas()
  need(s.watched === 2 && s.next.item.titleId === parts[2] && s.next.item.available, 'посмотрено 2 из 4, следующая — третья')
  need((await sagas(other))[0].watched === 0, 'у другого — своё')
  const whole = await get(`/api/sagas/${fr}`)
  need(whole.parts.map(p => p.item.id ?? 0).length === 5 && whole.parts.map(p => p.item.title).join() === saga.map(f => f.title).join(), 'на странице саги все пять частей по порядку выхода')
  need(whole.parts.map(p => Number(p.out)).join('') === '11110' && whole.parts.map(p => Number(p.item.available)).join('') === '11100', 'видно, что ещё не вышло и чего нет на сервере')
  need((await get(`/api/titles/${parts[0]}`)).saga.id === fr, 'со страницы фильма можно перейти к саге')
  sql(`INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms) VALUES (:'u', :'t', 3000000, 6000000);`, { u: viewer.id, t: parts[2] })
  need(Math.abs((await sagas())[0].next.progress - 0.5) < 0.01, 'начатая часть — с того же места')
  await ok(viewer, 'PUT', `/api/titles/${parts[2]}/watched`, { watched: true })
  const fourth = (await sagas())[0].next
  need(fourth.item.id === saga[3].id && !fourth.item.available, 'следующей бывает и та, которой на сервере нет')
  sql(`UPDATE users SET max_age = 6 WHERE id = :'id';`, { id: kid.id })
  need((await kid('GET', `/api/sagas/${fr}`)).status === 404 && (await sagas(kid)).length === 0, 'не по возрасту — саги нет')
  need((await viewer('GET', '/api/sagas/00000000-0000-7000-8000-000000000000')).status === 404, 'неизвестная сага — 404')

  // ─── TMDB молчит ───
  down = true
  await run()
  need((await page('movies-out')).includes(pier.title) && (await sagas()).length === 1, 'TMDB не отвечает — полки и саги на месте')
}
catch (e) { failed = true; console.error('✗', e.message) }
finally { for (const f of undo) await f().catch(e => console.error('уборка:', e.message)) }
process.exit(failed ? 1 : 0)
