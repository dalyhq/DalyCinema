#!/usr/bin/env node
// Вкладка «Сериалы» вживую: «Мои сериалы» (что включить, чего нет на сервере, чего ждать, что уходит) и полка «Можно смотреть целиком».
// Интернет не нужен: за TMDB отвечает сама проверка, поэтому сервер запускается с её адресом:
//   DALYCINEMA_TMDB_URL=http://127.0.0.1:8823 DALYCINEMA_TMDB_KEY=check … node tools/check-series.mjs [http://localhost:8500]
import http from 'node:http'
import { client, env, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmdb = new URL(env.DALYCINEMA_TMDB_URL ?? 'http://none')
if (tmdb.hostname !== '127.0.0.1') throw new Error('нужен сервер с DALYCINEMA_TMDB_URL=http://127.0.0.1:<порт>')
const N = 990_000_000
const day = n => new Date(Date.now() + n * 86_400_000).toISOString().slice(0, 10)

// ─── Вымышленные сериалы: у серии — через сколько дней выйдет (минус — вышла) ───
const shows = new Map()
const show = (id, title, status, seasons, extra = {}) => { const s = { id: N + id, title, status, seasons, ...extra }; shows.set(s.id, s); return s }
const weekly = (count, first) => Array.from({ length: count }, (_, i) => first + i * 7)
const GOING = 'Returning Series'
const harbour = show(1, 'Проверочная гавань', GOING, [weekly(8, -31)])
const soon = show(2, 'Скорый маяк', GOING, [weekly(4, -19)])
const later = show(3, 'Поздний маяк', GOING, [weekly(4, -15)])
const over = show(4, 'Дочитанный архив', 'Ended', [weekly(3, -400)])
const back = show(5, 'Вернувшийся паром', GOING, [weekly(3, -400), weekly(3, -9)])
const quiet = show(6, 'Молчаливый телеграф', GOING, [weekly(3, -90)])
const [paused, dropped, hidden, closed] = ['Отложенный причал', 'Брошенный причал', 'Убранный причал', 'Закрытый причал'].map((t, i) => show(10 + i, t, GOING, [weekly(8, -31)]))
const anime = show(20, 'Проверочный фонарь', GOING, [weekly(8, -31)], { anime: true })
const ready = show(30, 'Готовый остров', 'Ended', [weekly(4, -300), weekly(4, -100)])
const far = ['Ветряная башня', 'Сад у пролива', 'Мост без имени', 'Семь колодцев'].map((t, i) => show(40 + i, t, i ? 'Ended' : GOING, [weekly(4, -100)]))
const middle = show(50, 'Половина зимы', GOING, [weekly(4, -400), weekly(8, -10)])
const farAnime = show(51, 'Далёкий фонарь', 'Ended', [weekly(4, -100)], { anime: true })

const place = (s, n, i) => ({ season_number: n + 1, episode_number: i + 1, name: `Серия ${i + 1}`, air_date: day(s.seasons[n][i]) })
function details(s) {
  const all = s.seasons.flatMap((eps, n) => eps.map((at, i) => ({ at, ...place(s, n, i) })))
  return { id: s.id, name: s.title, overview: 'Вымышленный сериал для проверки', status: s.status, genres: [], original_language: 'en', vote_average: 7, vote_count: 100, first_air_date: all[0].air_date,
    seasons: s.seasons.map((e, n) => ({ season_number: n + 1, episode_count: e.length, name: `Сезон ${n + 1}` })),
    last_episode_to_air: all.findLast(e => e.at <= 0) ?? null, next_episode_to_air: all.find(e => e.at > 0) ?? null }
}
const provider = http.createServer((q, r) => {
  const [, kind, id, , season] = new URL(q.url, 'http://x').pathname.split('/')
  const s = kind === 'tv' && shows.get(Number(id))
  r.setHeader('content-type', 'application/json')
  r.end(JSON.stringify(!s ? { results: [], genres: [], total_pages: 1 } : season ? { episodes: s.seasons[season - 1].map((_, i) => place(s, season - 1, i)) } : details(s)))
}).listen(Number(tmdb.port), '127.0.0.1')
await new Promise((ok, no) => provider.once('listening', ok).once('error', no))

const undo = []
let failed = false
try {
  const api = await client(base)
  const get = async (path, as) => { const r = await as('GET', path); if (r.status !== 200) throw new Error(`${path}: ${r.status} ${r.text}`); return r.json }
  const library = name => { const id = sql(`INSERT INTO libraries (name, kind, path) VALUES (:'n', 'series', '/check/' || :'n') RETURNING id;`, { n: name }); undo.push(async () => { sql(`DELETE FROM libraries WHERE id = :'id';`, { id }) }); return id }
  const [open, shut] = ['Проверка сериалов', 'Закрытая проверка'].map(library)
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE tmdb_id >= ${N}; DELETE FROM universe WHERE external_id >= ${N};`) })
  const who = people(base, undo)
  const me = who('Зритель проверки', 'viewer')
  sql(`UPDATE users SET library_ids = ARRAY[:'l']::uuid[] WHERE id = :'u';`, { l: open, u: me.id })

  /** Тайтл на сервере: `seasons` — сколько сезонов уже заведено, `have` — у скольких первых серий есть файл. */
  const own = (s, { have, seasons = s.seasons.length, lib = open }) => {
    s.uuid = sql(`INSERT INTO titles (kind, anime, title, search_names, status, tmdb_id, votes, metadata_at) VALUES ('series', ${!!s.anime}, :'t', ARRAY[lower(:'t')], :'s', ${s.id}, 100, now()) RETURNING id;`, { t: s.title, s: s.status })
    s.seasons.slice(0, seasons).forEach((eps, n) => {
      sql(`INSERT INTO seasons (title_id, number) VALUES ('${s.uuid}', ${n + 1}) ON CONFLICT DO NOTHING;
        INSERT INTO episodes (title_id, season, number, title, air_date, announced) VALUES ${eps.map((at, i) => `('${s.uuid}', ${n + 1}, ${i + 1}, 'Серия ${i + 1}', '${day(at)}', true)`)};`)
    })
    sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) SELECT '${lib}', '/check/' || e.id || '.mkv', 'video', 1000, now(), 'matched', e.title_id, 1500000 FROM (SELECT * FROM episodes WHERE title_id = '${s.uuid}' ORDER BY season, number LIMIT ${have}) e;
      INSERT INTO file_episodes SELECT f.id, e.id FROM files f JOIN episodes e ON f.path = '/check/' || e.id || '.mkv' WHERE e.title_id = '${s.uuid}';`)
  }
  /** Досмотрел первые `count` серий `ago` дней назад. */
  const watched = (s, count, ago) => sql(`INSERT INTO watch_state (user_id, title_id, episode_id, watched, plays, updated_at) SELECT '${me.id}', title_id, id, true, 1, now() - interval '${ago} days' FROM (SELECT * FROM episodes WHERE title_id = '${s.uuid}' ORDER BY season, number LIMIT ${count}) e;`)
  own(harbour, { have: 4 })
  watched(harbour, 2, 9)
  sql(`INSERT INTO watch_state (user_id, title_id, episode_id, position_ms, duration_ms, watched, updated_at) SELECT '${me.id}', title_id, id, 600000, 1500000, false, now() - interval '9 days' FROM episodes WHERE title_id = '${harbour.uuid}' AND number = 3;`)
  for (const [s, seen, ago] of [[later, 3, 1], [soon, 3, 5], [over, 3, 1], [quiet, 3, 1]]) { own(s, { have: seen }); watched(s, seen, ago) }
  own(back, { have: 3, seasons: 1 })
  watched(back, 3, 300)
  sql(`UPDATE titles SET metadata_at = now() - interval '2 days' WHERE id = '${back.uuid}';`)
  for (const s of [paused, dropped, hidden, closed, anime]) { own(s, { have: 4, lib: s === closed ? shut : open }); watched(s, 2, 2) }
  for (const [s, status] of [[paused, 'paused'], [dropped, 'dropped']]) need((await me('PUT', `/api/titles/${s.uuid}/status`, { status })).status < 300, `статус «${status}» поставлен`)
  need((await me('DELETE', `/api/continue/${hidden.uuid}`)).status < 300, 'сериал убран из «Продолжить»')

  // ─── Мои сериалы ───
  const mine = (section = 'series') => get(`/api/watching?section=${section}`, me)
  const at = p => p && `${p.season}×${p.episode}`
  const names = list => list.map(s => s.title.title).join(', ')
  let list = await mine()
  const first = list[0]
  need(first?.title.id === harbour.uuid, 'первым — то, что можно включить')
  need(first.left === 3 && first.ready === 2 && at(first.absent) === '1×5', 'вышло и не просмотрено три, на сервере две, пятой нет')
  need(first.next && at(first.next) === '1×6' && first.next.date === day(4), 'следующая серия и её дата')
  need(at(first.target) === '1×3' && first.target.state === 'resume' && first.target.positionMs === 600_000, 'кнопка продолжает начатую серию')
  need(names(list) === [harbour, soon, later, quiet, back].map(s => s.title).join(', '), `ждём — ниже и по дате, без даты — в конце: ${names(list)}`)
  need(list.slice(1).every(s => s.left === 0 && s.target === null), 'у досмотренного кнопки нет')
  need(!names(list).includes(over.title), 'закончившийся и досмотренный ушёл')
  need(!/причал/.test(names(list)), 'отложенных, брошенных, убранных и закрытых нет')
  need(names(await mine('anime')) === anime.title && !(await mine('movies')).length, 'аниме — только в своём разделе')
  need((await mine('all')).length === list.length + 1, 'section=all отдаёт и то, и другое')

  await api('POST', '/api/admin/schedule/watching/run')
  const returned = await until(async () => (await mine()).find(s => s.title.id === back.uuid && s.left), 30_000, 'новый сезон из описания')
  need(returned.left === 2 && returned.ready === 0 && returned.target === null && at(returned.absent) === '2×1' && at(returned.next) === '2×3', 'вышел новый сезон: на сервере его нет, и об этом сказано')
  need(names(await mine()).startsWith(`${harbour.title}, ${back.title}, ${soon.title}`), 'чего нет на сервере — ниже того, что можно включить, но выше ожидания')

  for (const n of [3, 4]) await me('PUT', `/api/titles/${harbour.uuid}/watched`, { watched: true, episodeId: sql(`SELECT id FROM episodes WHERE title_id = '${harbour.uuid}' AND number = ${n};`) })
  list = await mine()
  const done = list.find(s => s.title.id === harbour.uuid)
  need(done.left === 1 && done.ready === 0 && done.target === null, 'досмотрел всё, что есть: включать нечего, одна вышла и ждёт на стороне')
  await me('PUT', `/api/titles/${harbour.uuid}/status`, { status: 'paused' })
  need(!names(await mine()).includes(harbour.title), '«Отложить» убирает с полки')

  // ─── Можно смотреть целиком ───
  own(ready, { have: 8 })
  sql(`INSERT INTO universe (source, external_id, kind, anime, title, overview, votes, rating, age_rating, poster, detailed_at) VALUES ${[...far, middle, farAnime].map(s => `('tmdb', ${s.id}, 'series', ${!!s.anime}, '${s.title}', 'Вымышленный сериал', 500, 7.5, '12+', 'http://127.0.0.1/none.jpg', now())`)};`)
  // Заведено мимо сервера: о новом он узнаёт с любым действием человека
  await me('PUT', `/api/titles/${harbour.uuid}/status`, { status: 'dropped' })
  const shelf = async section => (await get(`/api/explore?section=${section}`, me)).shelves.find(s => s.id === 'series-whole')
  const whole = await until(async () => { const s = await shelf('series'); return s?.items.some(i => i.titleId === ready.uuid) && s }, 40_000, 'полка «Можно смотреть целиком»')
  const on = whole.items.map(i => i.title)
  need([ready, ...far].every(s => on.includes(s.title)), 'на полке закончившиеся и те, у кого последний сезон вышел целиком')
  need(!on.includes(middle.title) && !on.includes(farAnime.title), 'сезон на середине и аниме сюда не попали')
  need(![harbour, soon, over, back].some(s => on.includes(s.title)), 'начатого человеком на полке нет')
  need(whole.items.find(i => i.titleId === ready.uuid).reason === 'Сезонов: 2', 'под карточкой — сколько сезонов')
  need(!(await shelf('all')) && !(await shelf('anime')) && !(await shelf('movies')), 'полка есть только на вкладке сериалов')
  const page = await get('/api/explore/series-whole?section=series', me)
  need(page.pages === 1 && on.every(t => page.items.some(i => i.title === t)), 'полка открывается целиком')
  await me('PUT', `/api/titles/${ready.uuid}/watched`, { watched: true, episodeId: sql(`SELECT id FROM episodes WHERE title_id = '${ready.uuid}' AND season = 1 AND number = 1;`) })
  await until(async () => !(await get('/api/explore/series-whole?section=series', me)).items.some(i => i.titleId === ready.uuid), 30_000, 'начатый уходит с полки')
  need((await mine())[0].title.id === ready.uuid, 'начатый перешёл в «Мои сериалы»')
} catch (e) {
  failed = true
  console.log('✗', e.message)
} finally {
  for (const f of undo) await f().catch(e => { failed = true; console.log('✗ уборка:', e.message) })
  provider.close()
  provider.closeAllConnections()
}
process.exit(failed ? 1 : 0)
