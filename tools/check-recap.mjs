#!/usr/bin/env node
// Сезон и итоги года на живом сервере, без интернета: что посчитано, кому видно, когда зовут и что полка сезона спрашивает у TMDB.
// Нужны psql и сервер, у которого DALYCINEMA_TMDB_URL указывает на свободный порт 127.0.0.1, например http://127.0.0.1:8829/tmdb.
// Тайтлы и люди вымышлены. Меняет ключ TMDB в настройках.
//   node tools/check-recap.mjs [http://localhost:8500]
import { createServer } from 'node:http'
import { client, env, need, people, sql } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const at = new URL(env.DALYCINEMA_TMDB_URL)
if (at.hostname !== '127.0.0.1') throw new Error('DALYCINEMA_TMDB_URL должен указывать на 127.0.0.1')
const asked = []
const tmdb = createServer((q, r) => {
  const url = new URL(q.url, 'http://x')
  asked.push(url)
  const path = url.pathname.replace(/^\/tmdb/, '').replace(/^\/3/, '')
  const film = n => ({ id: 9000 + n, title: `Снежная станция ${n}`, original_title: `Snow ${n}`, original_language: 'en', overview: 'Про зиму', poster_path: `/p${n}.jpg`, backdrop_path: `/b${n}.jpg`, release_date: '2019-12-01', vote_average: 7, vote_count: 900, popularity: 100 - n, genre_ids: [35] })
  const cartoon = url.searchParams.get('with_genres') === '16'
  const body = path === '/discover/movie' && url.searchParams.has('with_keywords') ? { page: 1, total_pages: 1, total_results: 8, results: Array.from({ length: 8 }, (_, n) => film(n + (cartoon ? 50 : 1))) }
    : path.startsWith('/genre/') ? { genres: [{ id: 35, name: 'комедия' }, { id: 16, name: 'мультфильм' }] } : { page: 1, total_pages: 1, total_results: 0, results: [] }
  r.setHeader('content-type', 'application/json')
  r.end(JSON.stringify(body))
})
await new Promise(done => tmdb.listen(Number(at.port), '127.0.0.1', done))
const undo = [() => new Promise(done => { tmdb.closeAllConnections(); tmdb.close(done) })]
const person = people(base, undo)
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
let failed = false
try {
  const api = await client(base)
  const [mira, lev, short] = ['Мира', 'Лев', 'Гостья'].map(n => person(`${n} итоги`, 'viewer'))
  const kid = person('Ребёнок итоги', 'viewer')
  sql(`UPDATE users SET max_age = 12 WHERE id = '${kid.id}';`)
  const shelf = sql(`INSERT INTO libraries (name, kind, path) VALUES ('Итоги', 'movies', '/нет/итоги') RETURNING id;`)
  undo.unshift(async () => { sql(`DELETE FROM libraries WHERE id = '${shelf}';`) })
  const studio = sql(`INSERT INTO studios (name) VALUES ('Маяк итоги') RETURNING id;`)
  undo.push(async () => { sql(`DELETE FROM studios WHERE id = '${studio}';`) })
  const title = (name, kind, genres, age = 6, tmdbId = null) => {
    const id = sql(`INSERT INTO titles (kind, title, search_names, genres, age_rating, tmdb_id, year, metadata_at) VALUES (:'k', :'n', ARRAY[lower(:'n')], string_to_array(:'g', ','), '${age}+', ${tmdbId}, 2019, now()) RETURNING id;`, { k: kind, n: name, g: genres })
    undo.unshift(async () => { sql(`DELETE FROM titles WHERE id = '${id}';`) })
    const file = sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) VALUES ('${shelf}', '/нет/${id}.mkv', 'video', 1, now(), 'matched', '${id}', 6000000) RETURNING id;`)
    return { id, track: sql(`INSERT INTO tracks (file_id, idx, kind, codec, lang, studio_id) VALUES ('${file}', 1, 'audio', 'aac', 'ru', '${studio}') RETURNING id;`) }
  }
  const [ship, lamp, storm] = [title('Корабль во льдах', 'movie', 'Драма'), title('Лампа', 'movie', 'Комедия,Драма'), title('Буря', 'movie', 'Ужасы', 18)]
  const show = title('Смена на маяке', 'series', 'Детектив')
  sql(`INSERT INTO seasons (title_id, number) VALUES ('${show.id}', 1);`)
  const eps = [1, 2, 3].map(n => sql(`INSERT INTO episodes (title_id, season, number, title) VALUES ('${show.id}', 1, ${n}, 'Ночь ${n}') RETURNING id;`))
  /** Сеанс: когда по Гринвичу и сколько минут */
  const saw = (who, t, when, minutes, { ep = null, done = true, beside = [] } = {}) => sql(`INSERT INTO watch_log (id, user_id, title_id, episode_id, audio_track_id, platform, watched_ms, completed, started_at, beside)
    VALUES (gen_random_uuid(), '${who.id}', '${t.id}', ${ep ? `'${ep}'` : 'NULL'}, '${t.track}', 'web', ${minutes * 60_000}, ${done}, '${when}+00', '{${beside}}');`)
  const recap = async (who, year = 2025, tz = 'UTC') => who('GET', `/api/recap/${year}?tz=${encodeURIComponent(tz)}`)
  const of = (r, id) => ok(r, 'итоги').cards.find(c => c.id === id)
  const plain = s => s?.replaceAll('\u00a0', ' ')

  // ─── Рассказывать не о чем ───
  need((await recap(mira)).status === 404 && ok(await mira('GET', '/api/recap/years'), 'годы').length === 0, 'не смотрел — итогов нет')
  saw(short, ship, '2025-05-01 20:00', 90)
  saw(short, lamp, '2025-05-02 20:00', 10)
  need((await recap(short)).status === 404, 'меньше двух часов — рассказывать рано')

  // ─── Что посчитано ───
  saw(mira, ship, '2025-03-10 19:00', 110)
  saw(mira, ship, '2025-06-10 19:00', 100)
  saw(mira, lamp, '2025-06-11 18:00', 60, { done: false })
  eps.forEach((ep, i) => saw(mira, show, `2025-09-0${i + 1} 23:30`, 45, { ep, beside: i < 2 ? [lev.id] : [] }))
  saw(mira, storm, '2025-10-31 21:00', 0.5)
  saw(mira, lamp, '2025-12-31 23:30', 50)
  const one = await recap(mira)
  const ids = ok(one, 'итоги').cards.map(c => c.id)
  need(ids[0] === 'cover' && ids.at(-1) === 'finale' && ['time', 'top', 'five', 'genre', 'hours', 'day', 'voice', 'together'].every(x => ids.includes(x)), `карточки: ${ids.join(' ')}`)
  need(plain(of(one, 'time').value) === '7 ч 35 мин', `время: ${plain(of(one, 'time').value)}`)
  need(plain(of(one, 'finale').facts[1].value) === '2 фильма и 3 серии', 'досмотренное — без повторов и брошенного')
  need(of(one, 'top').value === 'Корабль во льдах' && of(one, 'top').guess.options[of(one, 'top').guess.answer] === 'Корабль во льдах' && of(one, 'top').guess.options.length === 3, 'главное за год и вопрос о нём')
  need(!one.text.includes('Буря'), 'полминуты — это не просмотр')
  need(of(one, 'genre').value === 'Драма' && of(one, 'genre').bars[0].share === 1, 'главный жанр')
  need(plain(of(one, 'day').value) === '10 марта' && plain(of(one, 'day').text) === '1 ч 50 мин', 'самый долгий день')
  need(of(one, 'voice').value === 'Маяк итоги', 'голос года — студия озвучки')
  need(of(one, 'together').value === 'Лев итоги' && plain(of(one, 'together').text) === 'Вы смотрели вместе 2 дня', 'компания года')

  // ─── Граница года — по часам человека ───
  need(plain(of(await recap(mira, 2025, 'Asia/Tokyo'), 'time').value) === '6 ч 45 мин', 'в Токио новогодний сеанс — уже следующий год')
  need((await recap(mira, 2025, 'Луна/Кратер')).status === 400, 'неизвестный часовой пояс — ошибка, а не чужое время')
  need((await recap(mira, 2024)).status === 404 && (await recap(mira, 99999)).status === 404, 'другого года нет')
  need(ok(await mira('GET', '/api/recap/years'), 'годы').join() === '2025', 'год — в списке')

  // ─── Чужое и закрытое ───
  need((await recap(lev)).status === 404, 'итоги у каждого свои')
  saw(kid, ship, '2025-03-10 12:00', 100)
  saw(kid, lamp, '2025-03-11 12:00', 60)
  saw(kid, storm, '2025-03-12 12:00', 300)
  const small = await recap(kid)
  need(!small.text.includes('Буря') && plain(of(small, 'time').value) === '2 ч 40 мин', 'закрытое по возрасту не названо и в сумму не вошло')

  // ─── На других языках ───
  for (const lang of ['en', 'uk']) {
    const { text } = await mira('GET', '/api/recap/2025', undefined, { 'accept-language': lang })
    need(lang === 'en' ? /Your 2025/.test(text) && !/Итоги|Время/.test(text) : /Підсумки року/.test(text) && !/Итоги|Время/.test(text), `${lang}: ни слова по-русски`)
  }

  // ─── Приглашение ───
  const now = new Date()
  const due = now.getUTCMonth() === 11 && now.getUTCDate() >= 15 ? now.getUTCFullYear() : now.getUTCMonth() === 0 ? now.getUTCFullYear() - 1 : null
  const invite = async who => ok(await who('GET', '/api/home'), 'главная').recap
  if (due) {
    const day = due === now.getUTCFullYear() ? `${due}-12-01` : `${due}-11-01`
    if (due !== 2025) { saw(lev, ship, `${day} 20:00`, 90); saw(lev, lamp, `${day} 22:00`, 60) } else { saw(lev, ship, '2025-11-01 20:00', 90); saw(lev, lamp, '2025-11-01 22:00', 60) }
    need((await invite(lev))?.year === due, 'в конце декабря и в январе главная зовёт')
    need(await invite(short) === null, 'кому рассказывать не о чем, того не зовёт')
    need((await lev('PUT', `/api/recap/${due}/seen`)).status === 204 && await invite(lev) === null, 'посмотрел — больше не зовёт')
    need((await lev('PUT', '/api/recap/2001/seen')).status === 204 && await invite(lev) === null, 'старый год отметку не сбрасывает')
    await lev('PATCH', '/api/me/settings', { autoplayNext: false })
    need(await invite(lev) === null, 'и другие настройки — тоже')
    need((await lev('PUT', `/api/recap/${now.getUTCFullYear() + 1}/seen`)).status === 404, 'будущий год отметить нельзя')
  } else need(await invite(mira) === null, 'весной, летом и осенью главная не зовёт')

  // ─── Сезон ───
  ok(await api('PATCH', '/api/admin/settings', { tmdbKey: 'vymyshlennyy-klyuch-0123456789' }), 'ключ')
  title('Снежная станция 5', 'movie', 'Комедия', 6, 9005)
  const month = now.getUTCMonth() + 1
  const explore = ok(await mira('GET', '/api/explore?section=all'), 'витрина')
  const season = explore.shelves.find(s => s.id === 'season')
  if ([12, 1, 2, 6, 7, 8].includes(month)) {
    need(season?.items.length === 8 && season.title && season.reason && season.tabs[0].id === 'season' && season.tabs.length > 3, `полка сезона: ${season?.title}, ${plain(season?.reason)}`)
    need(season.items[0].id === 9005 && season.items[0].available, 'первым — то, что уже есть на сервере')
    const first = asked.find(u => u.searchParams.has('with_keywords'))
    need(/\d+\|\d+/.test(first.searchParams.get('with_keywords')) && Number(first.searchParams.get('vote_count.gte')) >= 200, 'TMDB спрашивают по темам сезона и с порогом голосов')
    const tab = season.tabs.find(t => t.id !== 'season')
    need(ok(await mira('GET', `/api/explore/${tab.id}?section=all`), 'вкладка').title === season.title && asked.some(u => u.searchParams.get('with_genres') === tab.id.split('-')[1] && u.searchParams.has('with_keywords')), 'вкладка — та же тема и свой жанр')
    need((await mira('GET', '/api/explore/season-99')).status === 404 && (await mira('GET', '/api/explore/seasonal')).status === 404, 'чужой вкладки нет')
    need(!ok(await mira('GET', '/api/explore?section=series'), 'сериалы').shelves.some(s => s.id === 'season'), 'пустой полки в разделе нет')
  } else need(!season || season.tabs.length > 1, 'вне сезона полки нет')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(() => {})
process.exit(failed ? 1 : 0)
