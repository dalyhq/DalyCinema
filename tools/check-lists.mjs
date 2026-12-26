#!/usr/bin/env node
// Перенос списков на живом сервере, без интернета: вывоз в четыре формата, ввоз другому человеку и на «другой сервер», повторный
// ввоз, выгрузка Letterboxd архивом, чужое недоступно, негодные файлы отвергаются. Все тайтлы и люди вымышлены.
// Нужны psql и сервер, которому DALYCINEMA_TMDB_URL, DALYCINEMA_ANILIST_URL и DALYCINEMA_JIKAN_URL указывают на один свободный порт
// 127.0.0.1: http://127.0.0.1:8842/tmdb, …/anilist, …/jikan. Наполняет базу и меняет ключ TMDB, поэтому только на отдельной базе.
//   node tools/check-lists.mjs [http://localhost:8500]
import { randomBytes } from 'node:crypto'
import http from 'node:http'
import { crc32, deflateRawSync, gzipSync } from 'node:zlib'
import { client, env, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const [tm, ani, jik] = ['TMDB', 'ANILIST', 'JIKAN'].map(n => env[`DALYCINEMA_${n}_URL`] && new URL(env[`DALYCINEMA_${n}_URL`]))
if (tm?.hostname !== '127.0.0.1' || ani?.port !== tm.port || jik?.port !== tm.port) throw new Error('адреса TMDB, AniList и Jikan должны указывать на один порт 127.0.0.1')
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const N = 700_000 + randomBytes(2).readUInt16BE() * 100
const tt = n => `tt${N + n}`

// ─── TMDB и AniList ───
const film = (n, title, original, year) => ({ id: N + n, imdb: tt(n), movie: true, title: `${title} ${tag}`, original: `${original} ${tag}`, year })
const pier = film(1, 'Соляной причал', 'The Salt Pier', 2001)
const ferry = film(2, 'Последний паром', 'Last Ferry', 2010)
const storm = film(3, 'Завтрашний шторм', 'Tomorrow Storm', 2020)
const minus = { ...film(4, '', '', 1959), title: `-30- ${tag}`, original: `-30- ${tag}` }
const twin = film(5, 'Соляной причал', 'The Salt Pier', 1960)
const line = { id: N + 6, imdb: tt(6), title: `Дальняя линия ${tag}`, original: `Far Line ${tag}`, year: 2012, seasons: [3, 2] }
const all = [pier, ferry, storm, minus, twin, line]
const brief = f => f.movie
  ? { id: f.id, title: f.title, original_title: f.original, release_date: `${f.year}-05-05`, vote_count: 9, genre_ids: [18], original_language: 'en' }
  : { id: f.id, name: f.title, original_name: f.original, first_air_date: `${f.year}-05-05`, vote_count: 9, genre_ids: [18], original_language: 'en' }
const full = f => ({ ...brief(f), overview: 'Описание.', status: f.movie ? 'Released' : 'Ended', runtime: 100, genres: [{ id: 18, name: 'Драма' }], external_ids: { imdb_id: f.imdb },
  seasons: f.seasons?.map((n, i) => ({ season_number: i + 1, name: `Сезон ${i + 1}`, episode_count: n, air_date: `${f.year + i}-05-05` })) })
const relation = (relationType, id) => ({ relationType, node: { id, format: 'TV' } })
const media = (n, title, more) => ({ id: N + n, idMal: N + n + 50, type: 'ANIME', format: 'TV', status: 'FINISHED', episodes: 2, isAdult: false, title: { romaji: `${title} ${tag}`, english: null, native: null }, synonyms: [], popularity: 50, averageScore: 70, genres: [], startDate: { year: 2015, month: 1, day: 5 }, endDate: { year: 2015 }, duration: 20, tags: [], coverImage: {}, studios: { nodes: [] }, streamingEpisodes: [], staff: { edges: [] }, characters: { edges: [] }, relations: { edges: [] }, nextAiringEpisode: null, ...more })
const anime = [media(11, 'Kumo Toudai', { relations: { edges: [relation('SEQUEL', N + 12)] } }), media(12, 'Kumo Toudai 2nd Season', { startDate: { year: 2016, month: 1, day: 1 }, relations: { edges: [relation('PREQUEL', N + 11)] } }), media(13, 'Hikouki Cook', {})]
let down = false
let asked = 0
const fake = http.createServer((q, r) => {
  let body = ''
  q.on('data', (d) => { body += d }).on('end', () => {
    asked++
    const u = new URL(q.url, 'http://x')
    const say = (v, status = 200) => r.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(v))
    if (down) return say({}, 401)
    if (u.pathname.startsWith(jik.pathname)) return say({ data: [], pagination: { has_next_page: false } })
    if (u.pathname.startsWith(ani.pathname)) {
      const { query, variables: v = {} } = JSON.parse(body)
      if (query.includes('Media(id:')) { const m = anime.find(a => a.id === v.id); return m ? say({ data: { Media: m } }) : say({ errors: [{ message: 'Not Found.' }] }, 404) }
      const s = String(v.s ?? '').toLowerCase()
      const found = query.includes('idMal_in') ? anime.filter(a => v.ids.includes(a.idMal)) : query.includes('id_in') ? anime.filter(a => v.ids.includes(a.id)) : query.includes('media(search:') ? anime.filter(a => a.title.romaji.toLowerCase() === s) : []
      return say({ data: { Page: { pageInfo: { hasNextPage: false, lastPage: 1 }, media: found, airingSchedules: [] } } })
    }
    const path = u.pathname.slice(tm.pathname.length)
    const page = list => say({ page: 1, total_pages: 1, total_results: list.length, results: list.map(brief) })
    if (path.startsWith('/genre')) return say({ genres: [{ id: 18, name: 'Драма' }] })
    if (path.startsWith('/find/')) { const f = all.filter(x => x.imdb === path.slice(6)); return say({ movie_results: f.filter(x => x.movie).map(brief), tv_results: f.filter(x => !x.movie).map(brief) }) }
    const season = /^\/tv\/(\d+)\/season\/(\d+)$/.exec(path)
    if (season) { const n = all.find(x => x.id === Number(season[1]))?.seasons?.[season[2] - 1]; return n ? say({ episodes: Array.from({ length: n }, (_, i) => ({ episode_number: i + 1, name: `Серия ${i + 1}` })) }) : say({}, 404) }
    const one = /^\/(movie|tv)\/(\d+)$/.exec(path)
    if (one) { const f = all.find(x => x.id === Number(one[2]) && !!x.movie === (one[1] === 'movie')); return f ? say(full(f)) : say({}, 404) }
    if (path.startsWith('/search/')) {
      // Как у настоящего: ищется по любому названию, а в ответе — только на языке запроса и в оригинале
      const s = u.searchParams.get('query').toLowerCase()
      return page(all.filter(f => !!f.movie === path.endsWith('movie') && [f.title, f.original].some(t => t.toLowerCase() === s)))
    }
    say(path.endsWith('/images') ? {} : { results: [] })
  })
}).listen(Number(tm.port), '127.0.0.1')
await new Promise((r, no) => fake.once('listening', r).once('error', no))

/** Архив, как его пишет Letterboxd */
function pack(files) {
  const out = [], list = []
  let at = 0
  for (const [name, text] of files) {
    const [data, n] = [Buffer.from(text), Buffer.from(name)]
    const body = deflateRawSync(data)
    const head = Buffer.alloc(26)
    head.writeUInt16LE(20, 0); head.writeUInt16LE(8, 4); head.writeUInt32LE(crc32(data), 10); head.writeUInt32LE(body.length, 14); head.writeUInt32LE(data.length, 18); head.writeUInt16LE(n.length, 22)
    out.push(Buffer.from('PK\x03\x04'), head, n, body)
    const tail = Buffer.alloc(16)
    tail.writeUInt32LE(at, 12)
    list.push(Buffer.from('PK\x01\x02'), Buffer.from([20, 0]), head.subarray(0, 24), Buffer.alloc(2), tail.subarray(2), n)
    at += 30 + n.length + body.length
  }
  const dir = Buffer.concat(list)
  const end = Buffer.alloc(18)
  end.writeUInt16LE(files.length, 4); end.writeUInt16LE(files.length, 6); end.writeUInt32LE(dir.length, 8); end.writeUInt32LE(at, 12)
  return Buffer.concat([...out, dir, Buffer.from('PK\x05\x06'), end])
}

const undo = [async () => { fake.close(); fake.closeAllConnections() }]
let failed = false
try {
  const api = await client(base)
  await api('PATCH', '/api/admin/settings', { tmdbKey: `проверка-${tag}` })
  undo.unshift(async () => { await api('PATCH', '/api/admin/settings', { tmdbKey: null }) })
  const forget = () => sql(`DELETE FROM titles WHERE title LIKE '%${tag}' OR original_title LIKE '%${tag}';`)
  undo.unshift(async () => { forget() })
  const person = people(base, undo)
  const [one, two, three, four, five] = ['Мира', 'Рэн', 'Юки', 'Аоки', 'Ното'].map(n => person(`${n} ${tag}`, 'viewer'))
  const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
  const get = async (as, path) => ok(await as('GET', path), path)
  const adopt = async (provider, id, kind) => ok(await one('POST', '/api/discover', { provider, id, kind, anime: provider === 'anilist' }), 'завести').id
  const send = (as, raw, name = 'file') => as('POST', `/api/lists/import/file?name=${encodeURIComponent(name)}`, Buffer.from(raw), { 'content-type': 'application/octet-stream' })
  const wait = (as, state) => until(async () => { const i = await get(as, '/api/lists/import'); if (i.state === 'failed' && state !== 'failed') throw new Error(i.error); return i.state === state && i }, 40_000, `перенос: ${state}`)
  const preview = async (as, raw, name) => { ok(await send(as, raw, name), 'файл'); return wait(as, 'ready') }
  const move = async (as) => { ok(await as('POST', '/api/lists/import/start'), 'начать'); return (await wait(as, 'done')).result }
  const file = async (as, format) => {
    const r = await fetch(`${base}/api/lists/export/${format}`, { headers: { authorization: `Bearer ${as.token}` } })
    if (!r.ok) throw new Error(`${format}: ${r.status} ${await r.text()}`)
    return { text: await r.text(), name: r.headers.get('content-disposition'), type: r.headers.get('content-type'), cache: r.headers.get('cache-control') }
  }
  /** Список без дня выгрузки и без номеров, которые сервер узнаёт сам и в своё время */
  const essence = text => JSON.stringify(JSON.parse(text).titles.map(({ ids: _, ...t }) => t).sort((a, b) => (a.title < b.title ? -1 : 1)))

  // ─── Список первого человека ───
  const [p, f, s, m, l] = [await adopt('tmdb', pier.id, 'movie'), await adopt('tmdb', ferry.id, 'movie'), await adopt('tmdb', storm.id, 'movie'), await adopt('tmdb', minus.id, 'movie'), await adopt('tmdb', line.id, 'series')]
  const [k, c] = [await adopt('anilist', N + 11, 'series'), await adopt('anilist', N + 13, 'series')]
  for (const id of [k, c]) await get(one, `/api/titles/${id}/anime`)
  await until(() => sql(`SELECT count(*) FROM anime_seasons WHERE title_id IN ('${k}', '${c}');`) === '3', 20_000, 'сезоны AniList')
  const saw = (id, day, { ep = null, at = 0, plays = 1 } = {}) => sql(`INSERT INTO watch_state (user_id, title_id, episode_id, watched, position_ms, duration_ms, plays, updated_at) VALUES ('${one.id}', '${id}', ${ep ? `(SELECT id FROM episodes WHERE title_id = '${id}' AND season = ${ep[0]} AND number = ${ep[1]})` : 'NULL'}, ${!at}, ${at}, 6000000, ${plays}, '${day}T18:30:00Z');`)
  saw(p, '2024-02-03', { plays: 2 })
  saw(m, '2023-12-31')
  saw(l, '2024-03-01', { ep: [1, 1] }); saw(l, '2024-03-02', { ep: [1, 2] }); saw(l, '2024-03-03', { ep: [2, 1], at: 1234567 })
  saw(k, '2024-04-01', { ep: [1, 1] }); saw(k, '2024-04-02', { ep: [1, 2] }); saw(k, '2024-04-03', { ep: [2, 1] })
  const put = async (as, id, what, body) => ok(await as('PUT', `/api/titles/${id}/${what}`, body), what)
  await put(one, p, 'score', { score: 9 })
  await put(one, f, 'score', { score: 4 })
  await put(one, f, 'status', { status: 'completed' })
  await put(one, s, 'status', { status: 'planned' })
  await put(one, l, 'status', { status: 'paused' })
  await put(one, k, 'score', { score: 8 })
  await put(one, c, 'status', { status: 'dropped' })
  const counts = await get(one, '/api/lists/export')
  need(counts.json === 7 && counts.mal === 2 && counts.letterboxd === 3 && counts.imdb === 3, `сколько в каком файле: ${JSON.stringify(counts)}`)

  // ─── Свой файл: другой человек ───
  const own = await file(one, 'json')
  need(/filename="dalycinema-\d{4}-\d\d-\d\d\.json"/.test(own.name) && own.type === 'application/json' && own.cache === 'no-store', `имя файла: ${own.name}`)
  need(![one.id, `Мира ${tag}`, one.token].some(x => own.text.includes(x)), 'о самом человеке в файле ничего нет')
  const saved = JSON.parse(own.text)
  const far = saved.titles.find(t => t.title === line.title)
  need(saved.format === 'dalycinema-list' && far.ids.tmdb === line.id && far.ids.imdb === line.imdb && far.status === 'paused' && far.history.length === 3 && far.history[2].positionMs === 1234567 && far.history[0].at.startsWith('2024-03-01T18:30:00'), 'серии, даты, место остановки и номера на месте')
  need(saved.titles.find(t => t.anime && t.score)?.ids.mal === N + 61, 'номер MyAnimeList тоже')
  const first = await preview(two, own.text, 'dalycinema.json')
  need(first.source === 'dalycinema' && first.total === 7 && first.known === 0 && !first.missing.length && first.statuses.planned === 1 && first.statuses.paused === 1, `предпросмотр: ${JSON.stringify(first.statuses)}`)
  need((await get(two, '/api/lists/export')).json === 0, 'до согласия не перенесено ничего')
  const moved = await move(two)
  need(moved.moved === 7 && moved.kept === 0 && moved.added === 0 && moved.lost === 0, `перенос: ${JSON.stringify(moved)}`)
  const bare = text => text.replace(/"exportedAt":"[^"]+"/, '').split('\n')
  const theirs = bare((await file(two, 'json')).text)
  const off = bare(own.text).findIndex((x, i) => x !== theirs[i])
  need(off < 0, `обратный вывоз совпал буквально: ничего не потеряно${off < 0 ? '' : `\n${bare(own.text)[off]}\n${theirs[off]}`}`)

  // ─── Повтор и своё ───
  const again = await preview(two, gzipSync(own.text), 'dalycinema.json.gz')
  need(again.known === 7, 'повторный ввоз: всё уже есть')
  const none = await move(two)
  need(none.moved === 0 && none.kept === 7 && essence((await file(two, 'json')).text) === essence(own.text), 'повтор ничего не удвоил')
  await put(three, p, 'score', { score: 2 })
  await put(three, l, 'status', { status: 'dropped' })
  await preview(three, own.text)
  await move(three)
  const mine = JSON.parse((await file(three, 'json')).text).titles
  need(mine.find(t => t.title === pier.title).score.value === 2 && mine.find(t => t.title === line.title).status === 'dropped', 'поставленное здесь рукой перенос не тронул')

  // ─── MyAnimeList ───
  const mal = await file(one, 'mal')
  const rows = [...mal.text.matchAll(/<anime>[\s\S]*?<\/anime>/g)].map(([x]) => ['series_animedb_id', 'my_watched_episodes', 'my_status', 'my_score', 'my_finish_date'].map(t => x.match(`<${t}>(.*?)</${t}>`)[1]).join())
  need(/myanimelist-.*\.xml/.test(mal.name) && rows.sort().join('; ') === [`${N + 61},2,Completed,8,2024-04-02`, `${N + 62},1,Watching,8,0000-00-00`, `${N + 63},0,Dropped,0,0000-00-00`].join('; '), `по сезонам: ${rows.join('; ')}`)
  const fromMal = await preview(four, mal.text, 'что угодно.txt')
  need(fromMal.source === 'mal' && fromMal.total === 2 && fromMal.statuses.watching === 1 && fromMal.statuses.dropped === 1, 'файл MyAnimeList узнан по содержимому')
  await move(four)

  // ─── Letterboxd и IMDb ───
  const box = await file(one, 'letterboxd')
  const csv = box.text.trim().split('\r\n')
  need(csv[0] === 'tmdbID,imdbID,Title,Year,Rating10,WatchedDate' && csv.includes(`${pier.id},${pier.imdb},${pier.original},2001,9,2024-02-03`) && csv.includes(`${ferry.id},${ferry.imdb},${ferry.original},2010,4,`), `Letterboxd: ${csv[1]}`)
  need(csv.some(x => x.includes(`,'-30- ${tag},`)) && !box.text.includes(storm.original), 'название, похожее на формулу, обезврежено; «в планах» не названо просмотренным')
  const fromBox = await preview(four, box.text)
  need(fromBox.source === 'letterboxd' && fromBox.total === 3 && !fromBox.missing.length && fromBox.statuses.completed === 3, 'свой файл Letterboxd читается обратно')
  await move(four)
  const imdb = await file(one, 'imdb')
  need(imdb.text.startsWith('Const,Your Rating,Date Rated,Title,Original Title,URL,Title Type,IMDb Rating,Runtime (mins),Year,Genres,Num Votes,Release Date,Directors\r\n') && imdb.text.includes(`${pier.imdb},9,`), 'IMDb: столбцы как у них')
  need((await preview(five, imdb.text)).total === 3, 'и он читается обратно')
  const got = await move(five)
  need(got.moved === 3 && JSON.parse((await file(five, 'json')).text).titles.find(t => t.title === pier.title).score.value === 9, 'оценка из IMDb на месте')
  const fourth = JSON.parse((await file(four, 'json')).text).titles
  need(fourth.length === 5 && fourth.find(t => t.title === minus.title).history[0].at.startsWith('2023-12-31'), 'день просмотра из Letterboxd тот же')
  // Чужих номеров нет, название английское, год соседний
  const watched = `Date,Name,Year,Letterboxd URI\n2024-05-01,${twin.original},1961,a\n2024-05-02,Nowhere ${tag},1999,b\n`
  const zip = pack([['watched.csv', watched], ['ratings.csv', `Date,Name,Year,Letterboxd URI,Rating\n2024-05-01,${twin.original},1961,a,3.5\n`], ['watchlist.csv', `Date,Name,Year,Letterboxd URI\n2024-05-03,${storm.original},2020,c\n`], ['diary.csv', `Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n2024-05-01,${twin.original},1961,x,3.5,,,2024-04-30\n`], ['lists/a.zip', 'PK'], ['deleted/diary.csv', `Date,Name,Year\n2020-01-01,${ferry.original},2010\n`]])
  const archive = await preview(five, zip, 'letterboxd.zip')
  need(archive.total === 2 && archive.missing.join() === `Nowhere ${tag} (1999)` && archive.statuses.planned === 1, `архив Letterboxd: нет «${archive.missing}»`)
  const add = await move(five)
  const fifth = JSON.parse((await file(five, 'json')).text).titles
  const old = fifth.find(t => t.year === 1960)
  need(add.added === 1 && old.score.value === 7 && old.history[0].at.startsWith('2024-04-30') && fifth.find(t => t.title === storm.title).inList, 'архив: тёзка узнан по году, три с половиной звезды — семь, день из дневника')

  // ─── Другой сервер: тайтлов нет ───
  forget()
  need((await get(one, '/api/lists/export')).json === 0, 'сервер пуст')
  const abroad = await preview(one, own.text)
  need(abroad.total === 7 && !abroad.missing.length && abroad.known === 0, 'всё нашлось по номерам')
  const there = await move(one)
  need(there.added === 7 && there.moved === 7 && there.lost === 0, `заведено: ${JSON.stringify(there)}`)
  const back = JSON.parse((await file(one, 'json')).text).titles
  const short = t => JSON.stringify([t.status, t.score, t.inList, t.ownStatus, t.history])
  const same = saved.titles.filter(t => t.kind === 'movie' || t.history.length).every(t => back.some(b => b.year === t.year && b.kind === t.kind && short(b) === short(t)))
  need(same, 'на новом сервере то же: серии, даты, оценки и статусы')

  // ─── Чужое и негодное ───
  need((await fetch(`${base}/api/lists/export/json`)).status === 401 && (await fetch(`${base}/api/lists/import`)).status === 401, 'без входа не отдаётся ничего')
  need(!(await file(two, 'json')).text.includes(tag) && (await get(two, `/api/lists/export?user=${one.id}`)).json === 0, 'чужой список попросить нечем')
  need((await one('GET', '/api/lists/export/xls')).status === 400, 'неизвестный формат')
  const bombs = { 'архив-бомба': pack([['watched.csv', Buffer.alloc(60 << 20, 32)]]), 'бомба в gzip': gzipSync(Buffer.alloc(60 << 20, 32)), 'больше десяти мегабайт': Buffer.alloc(11 << 20, 65) }
  const scraps = { 'пустой': '', 'страница': '<html>', 'мусор': randomBytes(4000), 'обрезанный JSON': own.text.slice(0, 900), 'чужой JSON': '{"a":1}', 'обрезанный архив': zip.subarray(0, 300), 'архив без списков': pack([['a.txt', 'x'], ['b.zip', zip]]), 'таблица ни о чём': 'a,b\n1,2' }
  for (const [what, raw] of Object.entries({ ...bombs, ...scraps })) {
    const r = await send(two, raw)
    need(r.status === 400 && /[а-яё]{4}/.test(r.json.error.message), `${what}: ${r.json?.error.message}`)
  }
  need((await get(two, '/api/lists/import')).state === 'done', 'негодный файл прошлый перенос не портит')
  forget()
  down = true
  ok(await send(two, own.text), 'файл')
  need(/не отвечает/.test((await wait(two, 'failed')).error), 'каталог молчит — причина понятна, а не «ничего не нашли»')
  ok(await two('DELETE', '/api/lists/import'), 'забыть')
  need(await get(two, '/api/lists/import') === null, 'перенос забыт')
  console.log(`готово, запросов к подставным каталогам: ${asked}`)
}
catch (e) { failed = true; console.error('✗', e.message) }
finally { for (const f of undo) await f().catch(e => console.error('уборка:', e.message)) }
process.exit(failed ? 1 : 0)
