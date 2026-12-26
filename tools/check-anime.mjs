#!/usr/bin/env node
// Раздел «Аниме» на живом сервере, без интернета: расписание, сезоны, случайное, сведения о тайтле, свои статусы и оценки,
// перенос списка именем и файлом, филлеры, а ещё что бывает, когда AniList и Jikan молчат. Все тайтлы и люди вымышлены.
// Нужны ffmpeg, psql и сервер, которому DALYCINEMA_ANILIST_URL и DALYCINEMA_JIKAN_URL указывают на свободный порт 127.0.0.1:
// на нём проверка и отвечает за обе службы, например http://127.0.0.1:8661/anilist и http://127.0.0.1:8661/jikan.
//   node tools/check-anime.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, rmSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'
import { gzipSync } from 'node:zlib'
import { env, need, people, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const [ani, jik] = [env.DALYCINEMA_ANILIST_URL, env.DALYCINEMA_JIKAN_URL].map(u => u && new URL(u))
if (ani?.hostname !== '127.0.0.1' || ani.port !== jik?.port) throw new Error('DALYCINEMA_ANILIST_URL и DALYCINEMA_JIKAN_URL должны указывать на один порт 127.0.0.1')
// Только буквы: цифра в названии сошла бы за номер серии
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const undo = []
const person = people(base, undo)
const [admin, viewer, other, kid] = [person(`Админ ${tag}`, 'viewer,downloader,admin'), person(`Зритель ${tag}`, 'viewer'), person(`Сосед ${tag}`, 'viewer'), person(`Ребёнок ${tag}`, 'viewer')]
sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: kid.id })
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = viewer) => ok(await as('GET', path), path)
const put = async (path, body, as = viewer) => ok(await as('PUT', path, body), path)
const HOUR = 3600_000
const now = Date.now()

// ─── AniList и Jikan ───
const N = 100_000 + randomBytes(3).readUIntBE(0, 3) * 100
const PICTURE = `${ani.origin}/p.jpg`
const relation = (relationType, id, format = 'TV') => ({ relationType, node: { id, format } })
const media = (n, title, more = {}) => ({
  id: N + n, idMal: N + n + 50, type: 'ANIME', format: 'TV', status: 'FINISHED', episodes: 4, source: 'MANGA', isAdult: false, title: { romaji: title, english: null, native: null }, synonyms: [], popularity: 5000 - n,
  averageScore: 70, genres: ['Drama'], startDate: { year: 2020, month: 1, day: 5 }, endDate: { year: 2020 }, duration: 1, countryOfOrigin: 'JP', tags: [], description: 'Описание.', coverImage: { extraLarge: PICTURE, large: PICTURE }, bannerImage: null,
  studios: { nodes: [{ name: `Студия ${tag}` }] }, streamingEpisodes: [], staff: { edges: [] }, characters: { edges: [] }, relations: { edges: [] }, nextAiringEpisode: null, ...more,
})
const at = ms => Math.floor(ms / 1000)
const SHOW = `Kumo Toudai ${tag}`
const LONG = `Я переродился смотрителем маяка в мире, где море давно высохло, и теперь ко мне приходят корабли-призраки ${tag}`
const NEXT = now + 50 * HOUR
const all = [
  media(1, SHOW, {
    source: 'LIGHT_NOVEL', relations: { edges: [relation('SEQUEL', N + 2)] },
    characters: { edges: [
      { role: 'MAIN', node: { name: { full: 'Рин Асакура' }, image: { large: PICTURE } }, voiceActors: [{ id: N + 7, name: { full: `Мика Танабэ ${tag}` }, image: { large: null } }] },
      { role: 'SUPPORTING', node: { name: { full: 'Кот Фонарь' }, image: { large: null } }, voiceActors: [] },
      { role: 'SUPPORTING', node: { name: { full: 'Начальник Маяка' }, image: { large: null } }, voiceActors: [{ id: N + 8, name: { full: `Tanabe Goro ${tag}` }, image: { large: PICTURE } }] },
    ] },
  }),
  media(2, `${SHOW} Second Season`, { status: 'RELEASING', episodes: null, startDate: { year: 2026, month: 10, day: 3 }, relations: { edges: [relation('PREQUEL', N + 1)] }, nextAiringEpisode: { airingAt: at(NEXT), episode: 3 } }),
  media(3, LONG, { popularity: 9000, averageScore: 60, status: 'RELEASING', episodes: 12, startDate: { year: 2026, month: 10, day: 1 } }),
  media(4, `Ночной архив ${tag}`, { format: 'MOVIE', episodes: 1, averageScore: 90 }),
  media(5, `Закрытый показ ${tag}`, { isAdult: true }),
  media(6, `Повар дирижабля ${tag}`, { format: 'ONA', averageScore: 80 }),
  media(7, `Взрослый полдень ${tag}`),
  media(8, `Соляная дорога ${tag}`),
  media(9, `Соляная дорога, часть вторая ${tag}`, { relations: { edges: [relation('PREQUEL', N + 8)] } }),
]
const byId = id => all.find(m => m.id === id)
const airs = [
  { airingAt: at(now - 2 * HOUR), episode: 2, media: byId(N + 2) },
  { airingAt: at(NEXT), episode: 3, media: byId(N + 2) },
  { airingAt: at(now + 3 * HOUR), episode: 9, media: byId(N + 3) },
  { airingAt: at(now + 4 * HOUR), episode: 1, media: byId(N + 5) },
  { airingAt: at(now + 5 * HOUR), episode: 5, media: byId(N + 7) },
]
const lists = {
  [`mira${tag}`]: [
    { name: 'Watching', isCustomList: false, entries: [{ status: 'CURRENT', score: 8, media: byId(N + 2) }, { status: 'CURRENT', score: 0, media: byId(N + 3) }] },
    { name: 'Completed', isCustomList: false, entries: [{ status: 'COMPLETED', score: 9, media: byId(N + 1) }, { status: 'COMPLETED', score: 9, media: byId(N + 4) }, { status: 'DROPPED', score: 3, media: byId(N + 6) }] },
    { name: 'Planning', isCustomList: false, entries: [{ status: 'PLANNING', score: 0, media: byId(N + 8) }, { status: 'PLANNING', score: 0, media: byId(N + 5) }] },
    { name: 'Любимое', isCustomList: true, entries: [{ status: 'CURRENT', score: 1, media: byId(N + 4) }] },
  ],
}
const seen = { anilist: [], jikan: [] }
let down = false
let slowDown = 0
const page = (media, more = {}) => ({ Page: { pageInfo: { hasNextPage: false, lastPage: 1 }, media, ...more } })
function anilist({ query: q, variables: v = {} }) {
  if (q.includes('airingSchedules')) return page([], { airingSchedules: airs.filter(a => a.airingAt > v.from && a.airingAt < v.to) })
  if (q.includes('MediaListCollection')) { const l = lists[v.name]; return l ? { MediaListCollection: { hasNextChunk: false, lists: l } } : null }
  if (q.includes('idMal_in')) return page(all.filter(m => v.ids.includes(m.idMal)))
  if (q.includes('id_in')) return page(all.filter(m => v.ids.includes(m.id)))
  if (q.includes('media(search:')) return page(all.filter(m => m.title.romaji.toLowerCase().startsWith(String(v.s).toLowerCase()) && v.f.includes(m.format)))
  if (q.includes('recommendations')) return { Media: { recommendations: { nodes: [] } } }
  if (q.includes('Media(id:')) return byId(v.id) ? { Media: byId(v.id) } : null
  // Лента сезона: условия стоят прямо в запросе
  const formats = q.match(/format_in: \[([^\]]*)\]/)?.[1].split(', ') ?? []
  const year = Number(q.match(/seasonYear: (\d+)/)?.[1] ?? 0)
  const found = all.filter(m => !m.isAdult && formats.includes(m.format) && (!year || m.startDate.year === year))
  return page(found.sort((a, b) => (q.includes('SCORE_DESC') ? b.averageScore - a.averageScore : b.popularity - a.popularity)))
}
const server = http.createServer((q, r) => {
  let body = ''
  q.on('data', d => { body += d }).on('end', () => {
    const say = (status, json, headers = {}) => r.writeHead(status, { 'content-type': 'application/json', ...headers }).end(JSON.stringify(json))
    const url = new URL(q.url, 'http://x')
    if (url.pathname === '/p.jpg') return say(404, {})
    const jikan = url.pathname.startsWith(jik.pathname)
    seen[jikan ? 'jikan' : 'anilist'].push(jikan ? url.pathname + url.search : JSON.parse(body))
    if (down) return say(503, { errors: [{ message: 'отдыхаем' }] })
    if (!jikan) {
      if (slowDown > 0) { slowDown--; return say(429, {}, { 'retry-after': '1' }) }
      const data = anilist(JSON.parse(body))
      return data ? say(200, { data }) : say(404, { errors: [{ message: 'Not Found.' }], data: null })
    }
    const mal = Number(url.pathname.match(/anime\/(\d+)\/episodes/)?.[1])
    const first = url.searchParams.get('page') === '1'
    // Длинный список приходит страницами: пересказ — на второй
    if (mal === N + 51) return say(200, { data: first ? [{ mal_id: 1 }, { mal_id: 2, filler: true, recap: false }] : [{ mal_id: 3, filler: false, recap: true }, { mal_id: 4 }], pagination: { has_next_page: first } })
    say(200, { data: [], pagination: { has_next_page: false } })
  })
}).listen(Number(ani.port), '127.0.0.1')
await new Promise((r, no) => server.once('listening', r).once('error', no))
undo.unshift(async () => { server.close(); server.closeAllConnections() })

// ─── Медиа ───
const root = join(env.DALYCINEMA_MEDIA_ROOTS.split(/[:,]/)[0], `anime-${tag}`)
mkdirSync(join(root, SHOW), { recursive: true })
undo.unshift(async () => rmSync(root, { recursive: true, force: true }))
const FILES = [[1, 1], [1, 2], [1, 3], [1, 4], [2, 1], [2, 2]]
const two = n => String(n).padStart(2, '0')
for (const [s, e] of FILES) execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=12:d=4', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', join(root, SHOW, `${SHOW} S${two(s)}E${two(e)}.mkv`)])

const week = (() => { const d = new Date(now); d.setHours(0, 0, 0, 0); const from = new Date(d.getTime() - 24 * HOUR); return { from: from.toISOString(), to: new Date(from.getTime() + 7 * 24 * HOUR).toISOString() } })()
const schedule = (as, { from, to } = week) => get(`/api/anime/schedule?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`, as)
const importing = async (as, state) => until(async () => { const i = await get('/api/lists/import', as); if (i.state === 'failed' && state !== 'failed') throw new Error(i.error); return i.state === state && i }, 60_000, `перенос: ${state}`)

try {
  sql('DELETE FROM anime_cache;')
  const library = ok(await admin('POST', '/api/admin/libraries', { name: `Аниме ${tag}`, kind: 'anime', path: root }), 'медиатека')
  undo.unshift(async () => { await admin('DELETE', `/api/admin/libraries/${library.id}`) })
  ok(await admin('POST', `/api/admin/libraries/${library.id}/scan`), 'обход')
  const show = await until(async () => (await get(`/api/titles?q=${encodeURIComponent(SHOW)}`)).items?.find(t => t.anime && t.episodeCount === FILES.length), 60_000, 'разбор файлов')
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE anilist_id BETWEEN ${N} AND ${N + 99};`) })
  await until(() => sql(`SELECT count(*) FROM titles t WHERE t.id = :'t' AND t.anilist_id = ${N + 1};`, { t: show.id }) === '1', 30_000, 'описание с AniList')
  await until(() => sql(`SELECT count(*) FROM files WHERE title_id = :'t' AND analyzed_at IS NOT NULL;`, { t: show.id }) === String(FILES.length), 30_000, 'разбор роликов')
  // Взрослый тайтл лежит рядом: видеть его может не каждый
  const adult = sql(`INSERT INTO titles (kind, anime, title, search_names, year, age_rating, anilist_id, status) VALUES ('series', true, :'n', ARRAY[lower(:'n')], 2020, '18+', ${N + 7}, 'RELEASING') RETURNING id;`, { n: `Взрослый полдень ${tag}` })
  sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id) VALUES (:'l', :'p', 'video', 1, now(), 'matched', :'t');`, { l: library.id, p: join(root, 'полдень.mkv'), t: adult })

  // ─── Страница тайтла ───
  const before = await get(`/api/titles/${show.id}`)
  if (before.animeInfo === null) need(true, 'страница не ждёт AniList: о чём не спрашивали, того в ответе ещё нет')
  const info = await get(`/api/titles/${show.id}/anime`)
  need(info.format === 'TV' && info.source === 'LIGHT_NOVEL' && info.status === 'RELEASING' && info.studios[0] === `Студия ${tag}` && info.anilistId === N + 1, 'формат, первоисточник, студия, а статус — по всем сезонам')
  need(info.next.season === 2 && info.next.episode === 3, 'следующая серия — в счёте нашего списка, хотя её самой там ещё нет')
  need(Math.abs(Date.parse(info.next.airsAt) - NEXT) < 1000, 'время следующей серии')
  const [rin, cat] = info.characters
  need(rin.main && rin.name === 'Рин Асакура' && rin.actor.name === `Мика Танабэ ${tag}` && !cat.main && cat.actor === null, 'персонажи вместе с сэйю')
  need(rin.actor.personId && (await viewer('GET', `/api/people/${rin.actor.personId}`)).status === 200, 'у сэйю из титров есть страница')
  need((await get(`/api/titles/${show.id}`)).animeInfo?.source === 'LIGHT_NOVEL', 'дальше сведения приходят вместе с тайтлом')

  // Каталог из TMDB: тот же актёр записан по-русски, и ключ у него другой
  sql(`DELETE FROM credits WHERE title_id = :'t' AND person_id IN (SELECT id FROM people WHERE name = :'n');`, { n: `Tanabe Goro ${tag}`, t: show.id })
  sql(`WITH p AS (INSERT INTO people (name, key) VALUES (:'n', :'n') RETURNING id) INSERT INTO credits (title_id, person_id, job, role) SELECT :'t', id, 'actor', 'Маяка Начальник (voice)' FROM p;`, { n: `Горо Танабэ ${tag}`, t: show.id })
  const chief = (await get(`/api/titles/${show.id}/anime`)).characters[2]
  need(chief.actor.name === `Горо Танабэ ${tag}` && chief.actor.personId, 'актёр из титров узнан по персонажу, хотя имя записано иначе')

  // ─── Филлеры ───
  const eps = async season => get(`/api/titles/${show.id}/episodes?season=${season}`)
  const first = await until(async () => { const l = await eps(1); return l.some(e => e.filler) && l }, 30_000, 'филлеры')
  need(first.map(e => (e.filler ? 'f' : e.recap ? 'r' : '-')).join('') === '-fr-' && (await eps(2)).every(e => !e.filler && !e.recap), 'филлер и пересказ — на своих местах, второй сезон не задет')
  need((await get(`/api/titles/${show.id}`)).animeInfo.fillers === 2, 'сколько их, знает страница')
  const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4', 'mkv'], hdr: false, maxHeight: 1080, maxChannels: 2, ass: true }
  const play = async (e) => { const p = ok(await viewer('POST', '/api/playback', { titleId: show.id, episodeId: e.id, caps }), 'просмотр'); await viewer('DELETE', `/api/playback/${p.id}`); return p }
  need((await play(first[0])).next.number === 2, 'без настройки следующая — просто следующая')
  await put(`/api/titles/${show.id}/prefs`, { skipFillers: true })
  need((await get(`/api/titles/${show.id}`)).prefs.skipFillers === true && (await play(first[0])).next.number === 4, '«Пропускать филлеры»: следующая перешагивает филлер и пересказ')
  const four = await play(first[3])
  need(four.prev.number === 3 && four.next.season === 2 && (await play(first[1])).next.number === 4, 'назад и с самого филлера ходить можно')
  await put(`/api/titles/${show.id}/watched`, { watched: true, episodeId: first[0].id })
  need((await get(`/api/titles/${show.id}`)).target.episode === 4, 'и главная кнопка предлагает четвёртую')
  need((await get(`/api/titles/${show.id}`, other)).target.episode === 1 && !(await get(`/api/titles/${show.id}`, other)).prefs.skipFillers, 'у соседа всё по-прежнему')

  // ─── Свои статусы и оценка ───
  const marks = async (as = viewer, id = show.id) => { const d = await get(`/api/titles/${id}`, as); return [d.myStatus, d.myScore, d.inList] }
  const say = (status, as = viewer, id = show.id) => put(`/api/titles/${id}/status`, { status }, as)
  need((await marks())[0] === 'watching' && (await marks(other))[0] === null, 'начал — «Смотрю» само, не трогал — ничего')
  await put(`/api/titles/${show.id}/status`, { status: 'planned' }, other)
  need((await marks(other)).join() === 'planned,,true', '«В планах» — это «Мой список»')
  ok(await other('DELETE', `/api/titles/${show.id}/list`), 'убрать')
  need((await marks(other)).join() === ',,false', 'и обратно: убрал из списка — планов нет')
  ok(await other('PUT', `/api/titles/${show.id}/list`), 'в список')
  need((await marks(other))[0] === 'planned', 'положил в список — «В планах»')
  await put(`/api/titles/${show.id}/watched`, { watched: true }, other)
  need((await marks(other))[0] === 'watching', 'досмотрел всё, что вышло, а показ идёт — ещё «Смотрю»')
  sql(`UPDATE anime_seasons SET going = false WHERE title_id = :'t';`, { t: show.id })
  need((await marks(other))[0] === 'completed', 'показ окончен — «Просмотрено» само')
  await say('paused', other)
  need((await marks(other))[0] === 'paused', 'поставленное рукой важнее')
  await put(`/api/titles/${show.id}/watched`, { watched: true, episodeId: first[0].id }, other)
  need((await marks(other))[0] === 'paused', 'и просмотр его не перебивает')
  await say(null, other)
  need((await marks(other))[0] === 'completed', 'снял своё — снова считается само')
  const home = async as => (await get('/api/home', as)).shelves?.find(s => s.id === 'continue')?.items.some(i => (i.title?.id ?? i.id) === show.id) ?? false
  need(await home(viewer), 'начатое — в «Продолжить»')
  await say('dropped')
  need(!(await home(viewer)) && (await marks())[2] === false, 'брошенное ушло из «Продолжить» и из списка')
  await say('watching')
  need(await home(viewer), 'передумал — вернулось')
  need((await viewer('PUT', `/api/titles/${show.id}/status`, { status: 'loved' })).status >= 400 && (await viewer('PUT', `/api/titles/${show.id}/score`, { score: 11 })).status >= 400 && (await viewer('PUT', `/api/titles/${show.id}/score`, { score: 0 })).status >= 400, 'чужих слов и оценок сервер не берёт')
  await put(`/api/titles/${show.id}/score`, { score: 9 })
  need((await marks())[1] === 9 && (await marks(other))[1] === null, 'оценка — своя у каждого')
  need((await kid('PUT', `/api/titles/${adult}/status`, { status: 'watching' })).status === 404 && (await kid('PUT', `/api/titles/${adult}/score`, { score: 5 })).status === 404 && (await kid('GET', `/api/titles/${adult}/anime`)).status === 404, 'закрытый по возрасту тайтл не отметить и не расспросить')
  const tab = (status, as = viewer, more = '') => get(`/api/my?status=${status}${more}`, as)
  need((await tab('watching')).items.some(i => i.titleId === show.id && i.available && i.myScore === 9) && (await tab('watching')).counts.watching === 1, 'вкладка «Смотрю» с оценкой и счётом')
  need((await tab('completed', other)).items.length === 1 && (await tab('planned', other)).items.length === 0, 'тайтл лежит ровно в одной вкладке')
  // Вкус: «Брошено» и оценка весят столько же, сколько «не нравится» и «нравится», а прямое слово важнее
  const offered = async () => ok(await other('POST', '/api/pick', { available: true }), 'подбор').items.some(i => i.titleId === adult)
  await until(offered, 20_000, 'совет нетронутого тайтла')
  for (const [mark, body, word] of [['status', { status: 'dropped' }, 'брошенное'], ['score', { score: 2 }, 'двойку'], ['rating', { value: -1 }, '«не нравится»']]) {
    await put(`/api/titles/${adult}/${mark}`, body, other)
    need(!(await offered()), `${word} «Что посмотреть» не советует`)
    await put(`/api/titles/${adult}/${mark}`, { status: null, score: null, value: 0 }, other)
    need(await offered(), `${word} сняли — снова советует`)
  }
  need(sql(`SELECT concat_ws(' ', opinion(1::smallint, 2::smallint, 'dropped'), opinion(0::smallint, 9::smallint, 'dropped'), opinion(0::smallint, 6::smallint, NULL), opinion(-1::smallint, 10::smallint, NULL));`) === '1 1 0 -1', 'прямое слово важнее оценки, оценка — важнее «Брошено»')
  need((await viewer('GET', '/api/my?status=loved')).status >= 400 && (await viewer('GET', '/api/my?sort=x')).status >= 400, 'незнакомую вкладку не открыть')

  // ─── Расписание ───
  const s = await schedule(viewer)
  const ours = s.items.filter(a => a.item.titleId === show.id)
  need(s.ready && ours.length === 2 && ours[0].episode === 2 && ours[0].here && ours[0].mine && !ours[1].here && ours[1].episode === 3, 'своё узнано по второму сезону: вторая серия уже здесь, третьей ещё нет')
  const lone = s.items.find(a => a.item.title === LONG)
  need(lone && !lone.mine && !lone.here && lone.item.id === N + 3 && lone.item.posterUrl === PICTURE && lone.episode === 9, 'чужое — с номером AniList, чтобы открыть так же, как с витрины')
  need(!s.items.some(a => a.item.title.startsWith('Закрытый показ')), 'откровенного в расписании нет')
  need(s.items.map(a => a.airsAt).join() === s.items.map(a => a.airsAt).sort().join(), 'по времени')
  const small = await schedule(kid)
  need(!small.items.some(a => a.item.titleId === adult || !a.item.titleId) && s.items.some(a => a.item.titleId === adult), 'ребёнку не показано ни закрытое, ни неизвестного возраста')
  need((await schedule(other)).items.filter(a => a.mine).length === 0, 'досмотренное само по себе «моим» не считается')
  const [day] = [new Date(now + 3 * HOUR)]
  const part = await schedule(viewer, { from: new Date(day.getTime() - 60_000).toISOString(), to: new Date(day.getTime() + 60_000).toISOString() })
  need(part.items.length === 1, 'границы — миги зрителя, а не сутки сервера')
  need((await viewer('GET', `/api/anime/schedule?from=${week.from}&to=${new Date(now + 40 * 24 * HOUR).toISOString()}`)).status >= 400, 'месяц за раз не спросить')
  const asked = seen.anilist.length
  await schedule(viewer)
  await schedule(other)
  need(seen.anilist.length === asked, 'второй раз расписание берётся из памяти')

  // ─── Сезоны и случайное ───
  const season = q => get(`/api/anime/season?${q}`)
  const fall = await season('season=fall&year=2026')
  need(fall.season === 'fall' && fall.year === 2026 && fall.items[0].title === LONG && fall.items.length === 2, 'осень 2026: сначала популярное')
  const rated = await season('season=winter&year=2020&sort=rating')
  need(rated.items[0].title.startsWith('Ночной архив') && rated.items.every(i => !i.title.startsWith('Закрытый')), 'по оценке — другой порядок')
  need((await season('season=winter&year=2020&format=movie')).items.every(i => i.kind === 'movie') && (await season('season=winter&year=2020&format=ova')).items.map(i => i.title).join() === `Повар дирижабля ${tag}` && !(await season('season=winter&year=2020&format=tv')).items.some(i => i.kind === 'movie'), 'формат: сериал, фильм, ONA и OVA')
  for (const bad of ['season=fifth', 'year=1200', 'format=vhs', 'sort=x']) need((await viewer('GET', `/api/anime/season?${bad}`)).status >= 400, `не бывает: ${bad}`)
  need((await get('/api/anime/random')).title && (await get('/api/anime/random')).title !== SHOW, 'случайное — не то, что уже смотрят')

  // ─── Перенос по имени ───
  const go = async (as, body) => as('POST', '/api/lists/import', body)
  need(await get('/api/lists/import') === null, 'пока ничего не переносили')
  need((await go(viewer, { name: 'две строки' })).status >= 400 && (await go(viewer, { name: '' })).status >= 400, 'имя — только то, что бывает на AniList')
  await say('paused')
  slowDown = 1
  ok(await go(viewer, { name: `https://anilist.co/user/mira${tag}/animelist` }), 'перенос')
  const found = await importing(viewer, 'ready')
  need(found.total === 5 && found.source === 'anilist' && found.name === `mira${tag}` && found.statuses.watching === 2 && found.statuses.completed === 1 && found.statuses.dropped === 1 && found.statuses.planned === 1, `найдено: сезоны сложены вместе, ссылка вместо имени понята, просьба подождать — тоже ${JSON.stringify(found.statuses)}`)
  need(found.missing.length === 1 && found.missing[0].startsWith('Закрытый показ'), 'чего показать нельзя, названо в «не нашли»')
  need((await tab('planned')).total === 0, 'до согласия не перенесено ничего')
  ok(await viewer('POST', '/api/lists/import/start'), 'начать')
  const done = await importing(viewer, 'done')
  need(done.result.moved === 4 && done.result.kept === 1 && done.result.added === 4, `итог: ${JSON.stringify(done.result)}`)
  need((await marks()).join() === 'paused,9,false', 'поставленное рукой осталось: и «Отложено», и девятка')
  const id = n => sql(`SELECT id FROM titles WHERE anilist_id = ${N + n};`)
  need((await marks(viewer, id(4))).join() === 'completed,9,false' && (await marks(viewer, id(6))).join() === 'dropped,3,false' && (await marks(viewer, id(8))).join() === 'planned,,true', 'статусы и оценки на местах, «В планах» — в «Моём списке»')
  need((await tab('completed')).items.every(i => !i.available) && (await tab('completed')).total === 1, 'во вкладках есть и то, чего на сервере нет')

  // Человек поменял своё — повтор этого не трогает, а чужое обновляет
  await say('completed', viewer, id(6))
  await put(`/api/titles/${id(4)}/score`, { score: 6 })
  await say(null, viewer, id(8))
  lists[`mira${tag}`][0].entries[1].status = 'PAUSED'
  ok(await go(viewer, { name: `mira${tag}` }), 'ещё раз')
  await importing(viewer, 'ready')
  ok(await viewer('POST', '/api/lists/import/start'), 'начать')
  const again = await importing(viewer, 'done')
  need(again.result.added === 0 && (await marks(viewer, id(6)))[0] === 'completed' && (await marks(viewer, id(4)))[1] === 6 && (await marks(viewer, id(8))).join() === ',,false' && (await marks(viewer, id(3)))[0] === 'paused', 'повтор: своё цело, снятое не вернулось, остальное обновилось')
  need((await viewer('POST', '/api/lists/import/start')).status === 409, 'готовое второй раз не начать')
  ok(await go(viewer, { name: `nobody${tag}` }), 'нет такого')
  need(/нет, или его список закрыт/.test((await importing(viewer, 'failed')).error), 'незнакомое имя — понятная причина')
  ok(await viewer('DELETE', '/api/lists/import'), 'забыть')
  need(await get('/api/lists/import') === null, 'забыть перенос')

  // ─── Перенос файлом ───
  const row = (n, title, status, score = 0) => `<anime><series_animedb_id>${N + 50 + n}</series_animedb_id><series_title><![CDATA[${title}]]></series_title><my_score>${score}</my_score><my_status>${status}</my_status></anime>`
  const xml = `<?xml version="1.0" encoding="UTF-8" ?><!-- Created by Export --><myanimelist><myinfo><user_name>x</user_name></myinfo>${row(6, 'Повар', 'On-Hold', 7)}${row(9, 'Соляная 2', 'Completed', 10)}${row(8, 'Соляная', 'Completed', 8)}${row(4999, 'Клип к забытой песне', 'Completed')}</myanimelist>`
  const send = (raw, name = 'animelist.xml') => other('POST', `/api/lists/import/file?name=${encodeURIComponent(name)}`, raw, { 'content-type': 'application/octet-stream' })
  for (const [raw, name] of [[Buffer.from(xml), 'animelist.xml'], [gzipSync(xml), 'animelist.xml.gz']]) {
    ok(await send(raw, name), name)
    const f = await importing(other, 'ready')
    need(f.source === 'mal' && f.name === name && f.total === 2 && f.missing.join() === 'Клип к забытой песне' && f.statuses.paused === 1 && f.statuses.completed === 1, `${name}: два найдены, один — нет`)
  }
  ok(await other('POST', '/api/lists/import/start'), 'начать')
  await importing(other, 'done')
  need((await marks(other, id(6))).join() === 'paused,7,false' && (await marks(other, id(8))).join() === 'completed,9,false', 'из файла: оценка сезонов — средняя')
  for (const [raw, what] of [[Buffer.from('<html>не то</html>'), 'чужая страница'], [randomBytes(4000), 'мусор'], [Buffer.alloc(0), 'пустой файл'], [gzipSync(xml).subarray(0, 60), 'обрезанный архив'], [gzipSync(Buffer.alloc(60 << 20, 32)), 'архив-бомба'], [Buffer.alloc(11 << 20, 65), 'больше десяти мегабайт']]) {
    const r = await send(raw)
    need(r.status >= 400 && r.status < 500, `${what}: отказ (${r.status}), сервер цел`)
  }
  need((await get('/api/lists/import', other)).state === 'done', 'негодный файл не портит прошлый перенос')

  // ─── Службы молчат ───
  down = true
  sql(`UPDATE anime_cache SET at = now() - interval '60 days';`)
  const t0 = Date.now()
  const still = await schedule(viewer)
  const page2 = await get(`/api/titles/${show.id}`)
  need(still.items.length === s.items.length && page2.animeInfo.characters.length === 3 && (await eps(1))[1].filler && Date.now() - t0 < 2000, `AniList и Jikan молчат: прошлое показано сразу (${Date.now() - t0} мс)`)
  const far = { from: new Date(now + 60 * 24 * HOUR).toISOString(), to: new Date(now + 61 * 24 * HOUR).toISOString() }
  const empty = await schedule(viewer, far)
  need(empty.ready === false && empty.items.length === 0, 'о чём не спрашивали, о том честно: ответа пока нет')
  sql('DELETE FROM anime_cache WHERE key LIKE \'about:%\';')
  const t1 = Date.now()
  need((await get(`/api/titles/${show.id}`)).animeInfo === null && await get(`/api/titles/${show.id}/anime`) === null && Date.now() - t1 < 10_000, 'без AniList тайтл открывается как раньше')
  down = false
  await sleep(100)
  need((await play(first[0])).next.number === 4, 'и филлеры по-прежнему перешагиваются')
}
finally { for (const f of undo) await f().catch(e => console.log('уборка:', e.message)) }
