#!/usr/bin/env node
// «Нужная озвучка» и «Что взять в этом сезоне» на живом сервере, без интернета: отметки на карточках, до какой серии
// дошла студия, новость о серии в любимой озвучке — одна и без повторов, предложение студии, новинки сезона по вкусу.
// Нужны ffmpeg, psql и сервер с DALYCINEMA_FOLLOW_EVERY=2, которому DALYCINEMA_ANILIST_URL указывает на свободный порт
// 127.0.0.1, например http://127.0.0.1:8662/anilist. Второй аргумент — сам сервер: проверка запустит его ещё раз рядом.
//   node tools/check-dubs.mjs [http://localhost:8500] [target/debug/dalycinema]
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { env, need, people, root, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const binary = resolve(process.argv[3] ?? join(root, 'target/debug/dalycinema'))
const ani = new URL(env.DALYCINEMA_ANILIST_URL ?? 'http://нет')
if (ani.hostname !== '127.0.0.1') throw new Error('DALYCINEMA_ANILIST_URL должен указывать на 127.0.0.1')
// Только буквы: цифра в названии сошла бы за номер серии
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const undo = []
const person = people(base, undo)
const boss = person(`Админ ${tag}`, 'viewer,admin')
const mira = person(`Мира ${tag}`, 'viewer')
const scout = person(`Лев ${tag}`, 'viewer,finder')
const plain = person(`Сосед ${tag}`, 'viewer')
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = mira) => ok(await as('GET', path), path)
const send = async (method, path, body, as = boss) => ok(await as(method, path, body), `${method} ${path}`)

// ─── AniList: сезон на двух страницах ───
const now = new Date()
const SEASON = [['WINTER', 'SPRING', 'SUMMER', 'FALL'][Math.floor(now.getUTCMonth() / 3)], now.getUTCFullYear()]
const N = 7_000_000 + randomBytes(2).readUInt16BE() * 100
const PICTURE = `http://127.0.0.1:${ani.port}/p.jpg`
const media = (n, title, genres, more = {}) => ({
  id: N + n, idMal: null, type: 'ANIME', format: 'TV', status: 'RELEASING', episodes: 12, source: 'MANGA', isAdult: false, title: { romaji: title, english: title, native: null }, synonyms: [], popularity: 50_000 - n * 100,
  averageScore: 75, genres, startDate: { year: SEASON[1], month: now.getUTCMonth() + 1, day: 1 }, endDate: { year: null }, duration: 24, countryOfOrigin: 'JP', tags: [], description: 'Описание.', coverImage: { extraLarge: PICTURE, large: PICTURE }, bannerImage: null,
  studios: { nodes: [] }, streamingEpisodes: [], staff: { edges: [] }, characters: { edges: [] }, relations: { edges: [] }, nextAiringEpisode: null, ...more,
})
const loud = Array.from({ length: 8 }, (_, i) => media(i, `Kiriya ${'abcdefgh'[i]} ${tag}`, ['Action', 'Mecha']))
const quiet = Array.from({ length: 8 }, (_, i) => media(20 + i, `Shizuka ${'abcdefgh'[i]} ${tag}`, ['Mystery', 'Romance']))
const loved = Array.from({ length: 4 }, (_, i) => media(40 + i, `Yoru ${'abcd'[i]} ${tag}`, ['Mystery', 'Romance'], { status: 'FINISHED', startDate: { year: 2015, month: 1, day: 1 } }))
const server = http.createServer((q, r) => {
  let body = ''
  q.on('data', d => { body += d }).on('end', () => {
    if (q.url === '/p.jpg') return r.writeHead(404).end()
    const { query, variables: v = {} } = JSON.parse(body || '{"query":""}')
    const say = data => r.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ data }))
    const page = (media, last = 1, n = 1) => say({ Page: { pageInfo: { hasNextPage: n < last, lastPage: last }, media } })
    const all = [...loud, ...quiet, ...loved]
    if (query.includes('airingSchedules')) return say({ Page: { pageInfo: { hasNextPage: false }, airingSchedules: [] } })
    if (query.includes('id_in')) return page(all.filter(m => v.ids?.includes(m.id)))
    if (query.includes('recommendations')) return say({ Media: { recommendations: { nodes: [] } } })
    if (query.includes('Media(id:')) return say({ Media: all.find(m => m.id === v.id) ?? null })
    if (query.includes(`seasonYear: ${SEASON[1]}`)) {
      const n = Number(v.page ?? v.p ?? query.match(/page: (\d+)/)?.[1] ?? 1)
      return page(n === 1 ? loud : n === 2 ? quiet : [], 2, n)
    }
    page([])
  })
}).listen(Number(ani.port), '127.0.0.1')
await new Promise((r, no) => server.once('listening', r).once('error', no))
undo.unshift(async () => { server.close(); server.closeAllConnections() })

// ─── Источник раздач ───
const shelf = []
let asked = 0
const web = http.createServer((q, r) => {
  const u = new URL(q.url, 'http://x')
  r.setHeader('content-type', 'application/xml')
  if (u.searchParams.get('t') === 'caps') return r.end('<caps><server title="Проверка"/><searching><search available="yes" supportedParams="q"/></searching></caps>')
  if (u.pathname !== '/api') return r.writeHead(404).end()
  asked++
  const item = (title, i) => `<item><title>${title}</title><size>${800_000_000 + i}</size><enclosure url="http://127.0.0.1:${web.address().port}/file/${i}" length="${800_000_000 + i}" type="application/x-bittorrent"/><torznab:attr name="seeders" value="9"/></item>`
  r.end(`<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>${shelf.map(item).join('')}</channel></rss>`)
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))
undo.unshift(async () => { web.close(); web.closeAllConnections() })

// ─── Файлы ───
const folder = join(env.DALYCINEMA_MEDIA_ROOTS.split(/[:,]/)[0], `dubs-${tag}`)
undo.unshift(async () => rmSync(folder, { recursive: true, force: true }))
const [LANTERN, KITE] = [`Demo Lantern ${tag}`, `Demo Kite ${tag}`]
const [HARBOUR, ATTIC] = [`Harbour Voice ${tag}`, `Attic Sound ${tag}`]
let n = 0
function episode(show, e, studio) {
  mkdirSync(join(folder, show), { recursive: true })
  writeFileSync(join(folder, show, 'tvshow.nfo'), `<tvshow><title>${show}</title><plot>Проверка.</plot><year>2024</year><status>Returning Series</status></tvshow>`)
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=12:d=4', '-f', 'lavfi', '-i', 'sine=d=4', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac',
    '-metadata:s:a:0', `title=${studio}`, '-metadata:s:a:0', 'language=rus', '-metadata', `comment=${++n}`, join(folder, show, `${show} S01E0${e}.mkv`)])
}
const day = d => new Date(Date.now() + d * 864e5).toISOString().slice(0, 10)

try {
  const studio = Object.fromEntries([HARBOUR, ATTIC].map(name => [name, sql(`INSERT INTO studios (name) VALUES (:'name') RETURNING id;`, { name })]))
  undo.unshift(async () => { sql(`DELETE FROM studios WHERE id = ANY(:'ids');`, { ids: `{${Object.values(studio)}}` }) })
  for (const e of [1, 2]) episode(LANTERN, e, HARBOUR)
  episode(KITE, 1, HARBOUR)
  const library = await send('POST', '/api/admin/libraries', { name: `Аниме ${tag}`, kind: 'anime', path: folder })
  undo.unshift(async () => { await boss('DELETE', `/api/admin/libraries/${library.id}`); sql(`DELETE FROM titles WHERE title LIKE :'t';`, { t: `%${tag}` }) })
  const scan = async () => {
    const from = Date.now()
    await send('POST', `/api/admin/libraries/${library.id}/scan`)
    await until(async () => Date.parse((await get('/api/admin/libraries', boss)).find(l => l.id === library.id).lastScanAt) > from, 30_000, 'медиатека просмотрена')
    await sleep(700)
  }
  await scan()
  const card = async (name, as = mira) => (await get(`/api/titles?q=${encodeURIComponent(name)}`, as)).items[0]
  const show = (await until(() => card(LANTERN), 20_000, LANTERN)).id
  const kite = (await card(KITE)).id
  await until(() => sql(`SELECT count(*) FROM titles WHERE id = :'t' AND metadata_at IS NOT NULL;`, { t: show }) === '1', 20_000, 'описание')
  sql(`UPDATE episodes SET air_date = current_date - 20 WHERE title_id = :'t';
    INSERT INTO episodes (title_id, season, number, air_date) VALUES (:'t', 1, 3, :'a'), (:'t', 1, 4, :'a'), (:'t', 1, 5, :'b'), (:'t', 1, 6, :'c') ON CONFLICT (title_id, season, number) DO UPDATE SET air_date = excluded.air_date;`,
  { t: show, a: day(-3), b: day(-1), c: day(6) })
  const page = async (as = mira, id = show) => get(`/api/titles/${id}`, as)
  const say = d => d.dubs.map(r => `${r.studio === HARBOUR ? 'H' : 'A'} ${r.here?.episode ?? '-'}/${r.release?.episode ?? '-'}${r.all ? ' всё' : ''}`).join(', ')
  const pick = (ids, as) => send('PATCH', '/api/me/settings', { audioStudios: ids }, as)
  const news = async as => (await get('/api/notifications', as)).items.filter(x => x.kind === 'episode').map(x => x.text)

  // ─── Отметки ───
  need((await card(LANTERN)).dub === null && !(await page()).dubs.length, 'студию не выбрали — отметок нет')
  for (const p of [mira, scout]) await pick([studio[ATTIC], studio[HARBOUR]], p)
  const mark = await card(LANTERN)
  need(mark.dub?.studio === HARBOUR && mark.dub.here && (await page()).dub?.here, 'карточка: озвучка студии на сервере')
  need(say(await page()) === 'H 2/-', 'страница: дошла до второй серии')
  need((await get('/api/studios')).some(s => s.id === studio[HARBOUR]), 'студия есть в списке для выбора')
  for (const p of [mira, plain, scout]) await send('PUT', `/api/titles/${show}/list`, undefined, p)
  need(!(await news(mira)).length, 'медиатеку обошли впервые: серии в ней — не новости')

  // ─── Новость о серии на сервере ───
  episode(LANTERN, 3, 'Чужая озвучка')
  episode(LANTERN, 4, HARBOUR)
  await scan()
  const first = await news(mira)
  need(first.includes(`Новая серия в озвучке ${HARBOUR}: 1 сезон, серия 4`) && first.includes('Новая серия: 1 сезон, серия 3') && first.length === 2, 'ждущему — серия в его озвучке, а о другой — просто новая серия')
  need((await news(plain)).join() === 'Новые серии: 1 сезон, серии 3–4', 'соседу без любимых студий — как раньше')
  await scan()
  need((await news(mira)).length === 2 && say(await page()) === 'H 4/-', 'повторный обход молчит, страница знает новую серию')

  // ─── Раздачи: их находит слежение ───
  const indexer = await send('POST', '/api/admin/indexers', { name: `Проверка озвучек ${tag}`, kind: 'torznab', url: `http://127.0.0.1:${web.address().port}/api`, apiKey: tag })
  undo.unshift(async () => { await boss('DELETE', `/api/admin/indexers/${indexer.id}`) })
  // Подходящего по качеству слежение не найдёт: озвучка известна, а брать нечего
  const profile = await send('POST', '/api/admin/profiles', { name: `Проверка ${tag}`, heights: [2160], upgradeTo: 2160, langs: ['ru'], maxGbPerHour: 100, words: {} })
  undo.unshift(async () => { await boss('DELETE', `/api/admin/profiles/${profile.id}`) })
  shelf.push(`${LANTERN} S01E05 720p WEB-DL | ${HARBOUR}`, `${LANTERN} S01E01-06 720p WEB-DL | ${ATTIC}`)
  await send('PUT', `/api/titles/${show}/follow`, { mode: 'all', action: 'download', profileId: profile.id })
  undo.unshift(async () => { await boss('DELETE', `/api/titles/${show}/follow`) })
  await until(async () => say(await page(scout)).includes('/5'), 30_000, 'раздача с пятой серией')
  need(say(await page(scout)) === 'A -/5 всё, H 4/5 всё', 'тому, кто открывает раздачи, видно и их; невышедшая шестая не в счёт')
  need(say(await page()) === 'H 4/-', 'остальным — только то, что на сервере')
  await until(async () => (await news(scout)).some(t => t.includes('раздачах')), 45_000, 'новость о раздаче')
  const told = await news(scout)
  need(told.filter(t => /серия 5|–5/.test(t)).length === 1, 'о пятой серии сказано один раз, хотя озвучили две студии')
  need(!(await news(mira)).some(t => t.includes('раздачах')), 'зрителю без доступа к раздачам о них не говорят')
  need((await card(KITE, scout)).dub.here && asked > 0, 'карточка соседнего тайтла не изменилась')

  // ─── Перезапуск и приход той же серии на сервер ───
  await boss('DELETE', `/api/titles/${show}/follow`)
  // Начатая проверка слежения ещё доспросит своё
  await sleep(2500)
  const queries = asked
  await Promise.all([get('/api/titles', scout), get('/api/home', scout), get('/api/explore?section=anime', scout)])
  await sleep(300)
  need(asked === queries, 'ради отметок источники раздач не опрашивают')
  const data = mkdtempSync(join(tmpdir(), 'dalycinema-'))
  undo.unshift(async () => rmSync(data, { recursive: true, force: true }))
  const again = spawn(binary, { cwd: data, stdio: 'ignore', env: { ...process.env, ...env, DALYCINEMA_LISTEN: '127.0.0.1:8624', DALYCINEMA_DATA_DIR: data } })
  undo.unshift(async () => { again.kill() })
  await until(async () => (await fetch('http://127.0.0.1:8624/api/health').catch(() => null))?.ok, 40_000, 'второй запуск')
  await sleep(2000)
  again.kill()
  need((await news(scout)).join() === told.join(), 'после перезапуска новости не повторяются')
  episode(LANTERN, 5, HARBOUR)
  await scan()
  need((await news(scout)).join() === told.join(), 'серия из раздачи пришла на сервер — второй раз о ней не говорят')
  need((await news(mira))[0] === `Новые серии в озвучке ${HARBOUR}: 1 сезон, серии 4–5`, 'а тому, кто не знал, — говорят; непрочитанное дополняется')
  need(say(await page()) === 'H 5/- всё', 'озвучено всё, что вышло')
  await send('PUT', `/api/titles/${kite}/status`, { status: 'dropped' }, mira)
  episode(KITE, 2, HARBOUR)
  await scan()
  need(!(await get('/api/notifications', mira)).items.some(x => x.title === KITE), 'о брошенном не напоминают')

  // ─── Предложение студии ───
  const mine = as => get('/api/anime/dubs', as)
  need((await mine(plain)).suggest === null, 'предлагать пока нечего')
  for (const t of [show, kite]) await send('PUT', `/api/titles/${t}/prefs`, { audioStudioId: studio[HARBOUR] }, plain)
  need((await mine(plain)).suggest?.id === studio[HARBOUR] && !(await mine(plain)).studios.length, 'два тайтла в одной озвучке — предложим её')
  await send('PATCH', '/api/me/settings', { dubsDeclined: [studio[HARBOUR]] }, plain)
  need((await mine(plain)).suggest === null, 'отказался — больше не спросим')
  need((await mine(mira)).studios.map(s => s.name).join() === [ATTIC, HARBOUR].join(), 'любимые — по порядку')

  // ─── Что взять в этом сезоне ───
  // О сезоне сервер мог спросить ещё до проверки: пусть спросит заново
  sql(`DELETE FROM universe_asked WHERE key LIKE 'anime:%';`)
  undo.unshift(async () => { sql(`DELETE FROM universe WHERE source = 'anilist' AND external_id BETWEEN ${N} AND ${N + 99}; DELETE FROM universe_asked WHERE key LIKE 'anime:%';`) })
  const seasonal = async as => (await get('/api/explore?section=anime', as)).shelves.find(s => s.id === 'anime-season')
  const fresh = person(`Новичок ${tag}`, 'viewer')
  const common = await until(() => seasonal(fresh), 20_000, 'полка сезона')
  need(common.title === 'Аниме сезона' && common.items[0].title.startsWith('Kiriya'), 'вкус неизвестен — самое популярное, как прежде')
  sql(loved.concat(quiet[7]).map(m => `INSERT INTO titles (kind, anime, title, search_names, year, genres, anilist_id, metadata_at) VALUES ('series', true, '${m.title.romaji}', '{${m.title.romaji.toLowerCase()}}', 2015, '{детектив,романтика}', ${m.id}, now());`).join('\n')
    + `INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id) SELECT '${library.id}', '/dubs/' || id, 'video', 1, now(), 'matched', id FROM titles WHERE anilist_id BETWEEN ${N} AND ${N + 99};`)
  const own = i => sql(`SELECT id FROM titles WHERE anilist_id = ${i};`)
  for (const m of loved) sql(`INSERT INTO user_titles (user_id, title_id, liked, liked_at) VALUES ('${mira.id}', '${own(m.id)}', 1, now());`)
  await send('PUT', `/api/titles/${own(quiet[7].id)}/status`, { status: 'watching' })
  await send('PUT', `/api/titles/${own(quiet[7].id)}/status`, { status: 'watching' }, mira)
  await send('PUT', '/api/feedback', { external: { source: 'anilist', id: quiet[0].id, kind: 'series' }, value: 'hide' }, mira)
  await send('POST', '/api/admin/schedule/recommend/run')
  const personal = await until(async () => { const s = await seasonal(mira); return s?.title === 'Что взять в этом сезоне' && s.items[0].title.startsWith('Shizuka') && s }, 60_000, 'полка по вкусу')
  need(personal.items.slice(0, 6).every(i => i.title.startsWith('Shizuka')), 'любителю тихих историй — они, хотя популярны другие и лежат они на второй странице сезона')
  need(personal.items[0].reason && personal.items[0].reason.length < 90, `причина короткая: «${personal.items[0].reason}»`)
  const titles = personal.items.map(i => i.title)
  need(!titles.includes(quiet[0].title.romaji) && !titles.includes(quiet[7].title.romaji), 'скрытого и начатого среди них нет')
  const full = await get('/api/explore/anime-season?section=anime')
  need(full.title === personal.title && full.pages === 1 && full.items.length === 14, 'раздел целиком — весь сезон без лишнего')
  const sorted = await get('/api/anime/season?sort=taste')
  need(sorted.items.length === 14 && sorted.items[0].title === titles[0] && sorted.items[0].reason, 'и в «Сезонах» — порядок по вкусу')
  need((await get('/api/anime/season?sort=taste', fresh)).items[0].title.startsWith('Kiriya'), 'у кого вкуса ещё нет — популярное')
  need((await get('/api/explore?section=anime')).shelves.filter(s => s.id === 'anime-season').length === 1, 'полка одна')
  console.log('Всё в порядке')
} catch (e) {
  console.log('✗', e.message)
  process.exitCode = 1
} finally {
  for (const f of undo) await f().catch(e => console.log('  не убрано:', e.message))
}
