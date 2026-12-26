#!/usr/bin/env node
// Точный фильтр каталога и свои полки на живом сервере, без интернета. Всё кино — вымышленное, из tools/kino.mjs.
// Нужны psql и сервер с пустой базой, которому DALYCINEMA_TMDB_URL и DALYCINEMA_ANILIST_URL указывают на свободный порт 127.0.0.1:
// на нём проверка и отвечает, например http://127.0.0.1:8825/tmdb и http://127.0.0.1:8825/anilist. Меняет ключ TMDB в настройках.
//   node tools/check-filter.mjs [http://localhost:8500]
import { catalog, ended, serve } from './kino.mjs'
import { client, env, need, people, sql } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const at = new URL(env.DALYCINEMA_TMDB_URL)
if (at.hostname !== '127.0.0.1') throw new Error('DALYCINEMA_TMDB_URL должен указывать на 127.0.0.1')
const kino = await serve({ list: catalog(360), port: Number(at.port) })
const undo = [() => kino.close()]
const person = people(base, undo)
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const same = (a, b) => a.length === b.length && [...a].sort().join() === [...b].sort().join()
const q = o => new URLSearchParams(Object.entries(o)).toString()

try {
  const api = await client(base)
  await api('PATCH', '/api/admin/settings', { tmdbKey: 'vymyshlennyy-klyuch-0123456789' })
  const [mira, other] = [person('Мира', 'viewer'), person('Сосед', 'viewer')]
  const get = async (path, as = mira) => ok(await as('GET', path), path)
  /** Весь отбор, со всех страниц */
  const all = async (o, as = mira) => {
    const [first, items] = [await get(`/api/explore/all?${q(o)}`, as), []]
    for (let p = first; ; p = await get(`/api/explore/all?${q({ ...o, page: p.page + 1 })}`, as)) { items.push(...p.items); if (p.page >= p.pages) break }
    return { total: first.total, ids: [...new Set(items.map(i => i.id))] }
  }
  const truth = f => kino.list.filter(f).map(t => t.id)
  const film = t => t.kind === 'movie' && !t.anime
  const show = t => t.kind === 'series' && !t.anime

  // ─── Всё кино ───
  const fields = await get('/api/explore/filters?section=movies')
  need(fields.genres.some(g => g.id === '27') && fields.countries.includes('US') && !fields.status, 'фильмам предлагают жанры и страны, а статус — нет')
  const forAnime = await get('/api/explore/filters?section=anime')
  need(forAnime.status && !forAnime.countries.length, 'у аниме есть статус, а выбора страны нет: провайдер ищет только японское')
  const cases = [
    ['любой из жанров', { genres: '27,99' }, t => t.genres.some(g => [27, 99].includes(g))],
    ['кроме жанров', { withoutGenres: '18,28' }, t => !t.genres.some(g => [18, 28].includes(g))],
    ['годы от и до', { yearFrom: 1990, yearTo: 1999 }, t => t.year >= 1990 && t.year <= 1999],
    ['оценка не ниже, и не по горстке голосов', { minRating: 7 }, t => t.rating >= 7 && t.votes >= 100],
    ['страна', { country: 'FR' }, t => t.country === 'Франция'],
    ['длина', { minutesFrom: 90, minutesTo: 120 }, t => t.runtime >= 90 && t.runtime <= 120],
    ['всё вместе', { genres: '878,53', withoutGenres: '27', yearFrom: 1980, minutesTo: 131, country: 'US' }, t => t.genres.some(g => [878, 53].includes(g)) && !t.genres.includes(27) && t.year >= 1980 && t.runtime <= 131 && t.country === 'США'],
  ]
  // Восемь фильмов-аниме провайдер считает, а мы убираем: они в своём разделе
  for (const [name, o, f] of cases) {
    const [got, want] = [await all({ section: 'movies', ...o }), truth(t => film(t) && f(t))]
    need(want.length && same(got.ids, want) && got.total >= want.length && got.total <= want.length + 8, `${name}: ${got.ids.length} из ${want.length}, всего ${got.total}`)
  }
  for (const status of ['ended', 'continuing']) {
    const got = await all({ section: 'series', status })
    need(got.ids.length && same(got.ids, truth(t => show(t) && ended(t) === (status === 'ended'))), `сериалы по статусу ${status}: ${got.ids.length}`)
  }
  need(same((await all({ section: 'anime', genres: '35,18', status: 'ended' })).ids, truth(t => t.anime && t.kind === 'series' && t.genres.includes(35) && ended(t))), 'аниме: любой из жанров и статус; фильмов при статусе нет')
  need(same((await all({ section: 'movies', genre: '27', year: 1998 })).ids, truth(t => film(t) && t.genres.includes(27) && t.year === 1998)), 'прежние приложения с genre и year получают то же, что раньше')
  for (const [bad, where] of [['country=Франция', 'country'], ['status=x', 'status'], [`genres=${Array.from({ length: 11 }, (_, i) => i + 1)}`, 'genres'], ['studio=x', null]]) {
    const r = await mira('GET', `/api/explore/all?section=movies&${encodeURI(bad)}`)
    need(r.status === (where ? 400 : 404) && (!where || r.json.error.field === where), `негодное «${bad.slice(0, 20)}» — ${r.status}`)
  }

  // ─── На сервере ───
  const library = sql('SELECT id FROM libraries WHERE kind = \'movies\' LIMIT 1;')
  const put = (tmdb, title, genres, minutes, langs, original = 'en') => sql(`
    INSERT INTO titles (kind, anime, title, year, rating, genres, runtime_ms, original_lang, tmdb_id) VALUES ('movie', false, :'title', 2020, 7, string_to_array(:'genres', ','), ${minutes * 60_000}, nullif(:'original', ''), ${tmdb});
    INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) SELECT '${library}', '/filter/' || id, 'video', 1, now(), 'matched', id, runtime_ms FROM titles WHERE tmdb_id = ${tmdb};
    INSERT INTO tracks (file_id, idx, kind, codec, lang) SELECT f.id, n, 'audio', 'aac', l FROM files f JOIN titles t ON t.id = f.title_id, unnest(string_to_array(:'langs', ',')) WITH ORDINALITY x (l, n) WHERE t.tmdb_id = ${tmdb};
    SELECT id FROM titles WHERE tmdb_id = ${tmdb};`, { title, genres, langs, original })
  const known = truth(t => film(t) && t.genres.includes(27)).slice(0, 3)
  const ids = [put(known[0], 'Тихий коридор', 'Ужасы', 84, 'en,ru'), put(known[1], 'Долгая зима', 'Ужасы,Драма', 150, 'en'), put(known[2], 'Без языка', 'Драма', 100, 'ru', '')]
  undo.unshift(() => sql('DELETE FROM titles WHERE id = ANY(string_to_array(:\'ids\', \',\')::uuid[]);', { ids: ids.join() }))
  const here = async (o, as = mira) => (await get(`/api/titles?${q({ kind: 'movie', ...o })}`, as)).items.map(t => t.id)
  need(same(await here({ withoutGenres: 'ужасы' }), [ids[2]]), 'на сервере: кроме жанра')
  need(same(await here({ minutesFrom: 90, minutesTo: 120 }), [ids[2]]), 'на сервере: длина')
  need(same(await here({ dubbed: true }), [ids[0]]), 'на сервере: есть озвучка; язык оригинала неизвестен — не угадываем')

  // ─── Не смотрел ───
  const seen = (id, how) => sql(how === 'started' ? 'INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms) VALUES (:\'u\', :\'id\', 60000, 5000000);' : 'INSERT INTO user_titles (user_id, title_id, status) VALUES (:\'u\', :\'id\', \'completed\');', { u: mira.id, id })
  seen(ids[0], 'started')
  seen(ids[1], 'completed')
  const horror = await all({ section: 'movies', genres: '27' })
  const left = await all({ section: 'movies', genres: '27', unseen: true })
  need(same(horror.ids.filter(i => !left.ids.includes(i)), known.slice(0, 2)), 'всё кино: начатое и отмеченное просмотренным уходит с «не смотрел»')
  need(same((await all({ section: 'movies', genres: '27', unseen: true }, other)).ids, horror.ids), 'у соседа своё «не смотрел»')
  need(same(await here({ unplayed: true }), [ids[2]]) && (await here({ unplayed: true }, other)).length === 3, 'на сервере — тоже')

  // ─── Свои полки ───
  const make = (o, as = mira) => as('POST', '/api/shelves', { title: 'Ужасы на вечер', section: 'movies', source: 'all', query: 'genres=27&minutesTo=131&page=3&section=anime', ...o })
  const one = ok(await make({}), 'полка')
  need(one.query === 'genres=27&minutesTo=131' && !one.home, 'полка помнит только отбор: ни страницы, ни чужого раздела')
  const two = ok(await make({ title: 'Короткое', source: 'server', query: 'minutesTo=120&genres=ужасы,драма', home: true }), 'полка')
  let rows = await get('/api/shelves/rows?on=movies')
  need(rows.length === 2 && rows[0].items.every(i => i.provider === 'tmdb') && rows[0].items.length === 20 && rows[0].more, 'полка «всё кино» полна, и у неё есть «Все»')
  need(same(rows[1].items.map(i => i.id), [ids[0], ids[2]]) && !rows[1].more, 'полка сервера — из своих тайтлов')
  ids.push(put(990001, 'Новый короткий', 'Драма', 70, 'en'))
  need((await get('/api/shelves/rows?on=home')).flatMap(r => r.items.map(i => i.id)).includes(ids[3]), 'новое подходящее появилось само, и полка есть на главной')
  need(!(await get('/api/shelves/rows?on=series')).length, 'в чужом разделе её нет')
  ok(await mira('PUT', '/api/shelves/order', { ids: [two.id, one.id] }), 'порядок')
  ok(await mira('PATCH', `/api/shelves/${two.id}`, { title: '  Совсем короткое ', query: 'minutesTo=80', home: false }), 'правка')
  rows = await get('/api/shelves/rows?on=movies')
  need(rows[0].shelf.title === 'Совсем короткое' && same(rows[0].items.map(i => i.id), [ids[3]]) && !(await get('/api/shelves/rows?on=home')).length, 'порядок, название, отбор и главная меняются')
  for (const [o, where] of [[{ title: '  ' }, 'title'], [{ query: 'sort=rating' }, 'query'], [{ query: 'yearFrom=давно' }, 'query'], [{ query: 'dubbed=true' }, 'query'], [{ query: 'studio=x' }, 'studio'], [{ section: 'all' }, 'section'], [{ source: 'x' }, 'source'], [{ source: 'server', query: 'minutesTo=90&sort=x' }, 'sort']]) {
    const r = await make(o)
    need(r.status === 400 && r.json.error.field === where, `негодная полка (${where}: ${JSON.stringify(o)}) не заводится`)
  }
  const strange = await Promise.all([other('PATCH', `/api/shelves/${one.id}`, { title: 'Моё' }), other('DELETE', `/api/shelves/${one.id}`), other('PUT', '/api/shelves/order', { ids: [one.id, two.id] })])
  need(strange[0].status === 404 && strange[1].status === 404 && !(await get('/api/shelves', other)).length && (await get('/api/shelves'))[0].id === two.id, 'чужие полки не видны и не меняются')
  const many = await Promise.all(Array.from({ length: 24 }, (_, i) => make({ title: `Полка ${i}` })))
  need(many.filter(r => r.status === 200).length === 18 && (await get('/api/shelves')).length === 20, 'больше двадцати не завести, даже разом')
  sql('UPDATE shelves SET query = \'yearFrom=мусор\' WHERE id = :\'id\';', { id: two.id })
  rows = await get('/api/shelves/rows?on=movies')
  need(rows.length === 20 && !rows[0].items.length && rows[1].items.length, 'сломанная полка пуста, остальные на месте')
  need((await mira('DELETE', `/api/shelves/${one.id}`)).status === 204 && (await get('/api/shelves')).length === 19, 'полка удаляется')

  // ─── Без ключа TMDB: только аниме, у AniList ───
  await api('PATCH', '/api/admin/settings', { tmdbKey: null })
  const plain = await get('/api/explore/filters?section=anime')
  need(plain.genres.some(g => g.id === 'Comedy') && plain.countries.includes('KR'), 'без ключа — жанры и страны AniList')
  const ani = await all({ section: 'anime', genres: 'Comedy,Action', withoutGenres: 'Drama', yearFrom: 1990, status: 'ended', minutesTo: 45 })
  const want = truth(t => t.anime && t.kind === 'series' && t.ani.includes('Comedy') && t.year >= 1990 && ended(t) && t.runtime <= 45).map(id => id - 400000)
  need(want.length && same(ani.ids, want) && ani.total === null, `AniList понимает тот же отбор: ${want.length}; сколько всего — честно не знаем`)
} finally { for (const f of undo) await f() }
console.log('фильтр и свои полки в порядке')
