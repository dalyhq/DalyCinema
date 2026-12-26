#!/usr/bin/env node
// Слежение и заявки на живом сервере, без интернета: свой источник и свои раздающие на 127.0.0.1. Сервер сам берёт
// вышедшую серию, меняет её на лучшую, бросает мёртвую и негодную раздачи, исполняет заявку зрителя.
// Нужны короткие промежутки: сервер с DALYCINEMA_FOLLOW_EVERY=2 и DALYCINEMA_FOLLOW_STALL=6, и psql — завести зрителя.
//   node tools/check-follow.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, seed, sleep, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const day = n => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10)
const db = new URL(env.DALYCINEMA_DATABASE_URL)
const sql = (text, vars = {}) => execFileSync('psql', ['-XqAt', '-v', 'ON_ERROR_STOP=1', ...Object.entries(vars).flatMap(([k, v]) => ['-v', `${k}=${v}`])],
  { input: text, env: { ...process.env, PGHOST: db.hostname, PGPORT: db.port || '5432', PGUSER: db.username, PGPASSWORD: decodeURIComponent(db.password), PGDATABASE: db.pathname.slice(1) } }).toString().trim()

const clips = {}
for (const [height, size] of [[720, '1280x720'], [1080, '1920x1080']]) {
  const file = join(tmp, `${height}.mkv`)
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', `testsrc2=s=${size}:r=24:d=50`, '-f', 'lavfi', '-i', 'sine=d=50', '-c:v', 'libx264', '-preset', 'ultrafast', '-b:v', '1500k', '-g', '48', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-metadata:s:a:0', 'language=rus', file])
  clips[height] = readFileSync(file)
}
// Раздачи одного размера сервер счёл бы одной и той же: у каждой свой хвост
const own = (height, n) => Buffer.concat([clips[height], Buffer.from([0xec, 0x80 + n]), Buffer.alloc(n)])

// ─── Источник Torznab ───
const KEY = randomBytes(8).toString('hex')
const shelf = []
const labs = []
async function publish(title, data, { seeders = 5, dead = false } = {}) {
  const lab = Array.isArray(data) ? await seed(data.length > 1 ? 'Demo Harbour S01 1080p' : data[0].path, data) : await seed(`${title.replaceAll(' ', '.')}.mkv`, [{ path: `${title}.mkv`, data }])
  shelf.push({ title, seeders, size: lab.size, torrent: lab.torrent() })
  if (dead) lab.close()
  else labs.push(lab)
}
const web = http.createServer((q, r) => {
  const u = new URL(q.url, 'http://x')
  if (u.searchParams.get('apikey') !== KEY) return r.writeHead(401).end()
  if (u.pathname.startsWith('/file/')) return r.end(shelf[Number(u.pathname.slice(6))].torrent)
  r.setHeader('content-type', 'application/xml')
  if (u.searchParams.get('t') === 'caps') return r.end('<caps><server title="Проверка"/><searching><search available="yes" supportedParams="q"/></searching></caps>')
  const item = (x, i) => `<item><title>${x.title}</title><size>${x.size}</size><enclosure url="http://127.0.0.1:${web.address().port}/file/${i}?apikey=${KEY}" length="${x.size}" type="application/x-bittorrent"/><torznab:attr name="seeders" value="${x.seeders}"/><torznab:attr name="peers" value="${x.seeders}"/></item>`
  r.end(`<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>${shelf.map(item).join('')}</channel></rss>`)
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))

const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
const undo = []
let failed = false
try {
  const api = await client(base)
  // Здесь проверяется, что бывает после начала загрузки. Осмотр отсеял бы мёртвую и битую раздачи раньше — он в check-look
  await api('PATCH', '/api/admin/settings', { lookInside: false })
  undo.push(() => api('PATCH', '/api/admin/settings', { lookInside: true }))
  const get = async p => (await api('GET', p)).json
  const libs = await get('/api/admin/libraries')
  const [series, movies] = ['series', 'movies'].map(k => libs.find(l => l.kind === k))
  need(series && movies, 'есть медиатеки сериалов и фильмов')
  const queue = async () => { for (const l of [series, movies]) await api('POST', `/api/admin/libraries/${l.id}/scan`) }
  const scan = async () => {
    const from = Date.now()
    await queue()
    await until(async () => (await get('/api/admin/libraries')).filter(l => [series.id, movies.id].includes(l.id)).every(l => Date.parse(l.lastScanAt) > from), 30_000, 'медиатеки просмотрены')
  }

  // ─── Каталог: сериал и фильм, у которых почти всё убрали с диска ───
  // Удалённый тайтл оставляет свои файлы пропущенными: в следующий раз нужны другие пути
  const tag = randomBytes(3).toString('hex')
  const dir = join(series.path, `Demo Beacon (2024) [${tag}]`)
  const film = join(movies.path, `Demo Comet (2021) [${tag}]`)
  const pier = join(series.path, `Demo Harbour (2024) [${tag}]`)
  const stay = join(movies.path, `Demo Keeper (2020) [${tag}]`)
  undo.push(async () => {
    for (const d of [dir, pier, film, stay]) rmSync(d, { recursive: true, force: true })
    for (const p of [series.path, movies.path]) for (const f of readdirSync(p)) if (/^Demo[ .](Beacon|Comet)/.test(f)) rmSync(join(p, f), { recursive: true })
    await queue()
  })
  for (const d of [dir, pier, film, stay]) mkdirSync(d, { recursive: true })
  for (const [d, name] of [[dir, 'Demo Beacon'], [pier, 'Demo Harbour']]) writeFileSync(join(d, 'tvshow.nfo'), `<tvshow><title>${name}</title><plot>Проверка.</plot><year>2024</year><runtime>1</runtime><status>Returning Series</status></tvshow>`)
  const names = [1, 2, 3, 4].map(n => `Demo Beacon - S01E0${n}`)
  const episodeFile = (d, name, number, aired, n) => {
    writeFileSync(join(d, `${name}.mkv`), own(720, n))
    writeFileSync(join(d, `${name}.nfo`), `<episodedetails><title>Ночь ${number}</title><plot>…</plot><season>1</season><episode>${number}</episode><aired>${day(aired)}</aired></episodedetails>`)
  }
  for (const [i, aired] of [-9, -2, -1, 1].entries()) episodeFile(dir, names[i], i + 1, aired, 100 + i)
  for (const n of [1, 2]) episodeFile(pier, `Demo Harbour - S01E0${n}`, n, n - 4, 120 + n)
  for (const [d, name, year, n] of [[film, 'Demo Comet', 2021, 110], [stay, 'Demo Keeper', 2020, 111]]) {
    writeFileSync(join(d, `${name} (${year}).mkv`), own(720, n))
    writeFileSync(join(d, 'movie.nfo'), `<movie><title>${name}</title><plot>Проверка.</plot><year>${year}</year><premiered>${year}-05-01</premiered><runtime>1</runtime></movie>`)
  }
  await scan()
  const find = async q => (await until(async () => (await get(`/api/titles?q=${encodeURIComponent(q)}`)).items[0], 10_000, q)).id
  const [show, harbour, comet, keeper] = [await find('Demo Beacon'), await find('Demo Harbour'), await find('Demo Comet'), await find('Demo Keeper')]
  for (const t of [show, harbour, comet, keeper]) undo.unshift(() => api('DELETE', `/api/admin/titles/${t}`))
  await until(async () => (await Promise.all([show, harbour].map(t => get(`/api/titles/${t}/episodes?season=1`)))).flat().every(e => e.airDate), 10_000, 'даты серий')
  for (const n of names.slice(1)) rmSync(join(dir, `${n}.mkv`))
  for (const d of [film, pier]) rmSync(d, { recursive: true })
  await scan()
  const gap = async () => (await get('/api/missing')).find(m => m.title.id === show)
  need((await gap()).episodes.map(e => e.number).join() === '2,3', 'недостающее: вышедшие серии 2 и 3, будущая не в счёт')
  const plan = (await get(`/api/calendar?from=${day(-10)}&to=${day(10)}`)).filter(x => x.title.id === show)
  need(plan.map(x => x.state).join() === 'available,missing,missing,upcoming' && plan.every(x => !x.followed), 'календарь: есть, нет, нет, скоро')

  // ─── Источник и профиль ───
  const mine = (await api('POST', '/api/admin/indexers', { name: 'Проверка слежения', kind: 'torznab', url: `http://127.0.0.1:${web.address().port}/api`, apiKey: KEY, priority: 3 })).json
  undo.unshift(() => api('DELETE', `/api/admin/indexers/${mine.id}`))
  const bad = (await api('POST', '/api/admin/indexers', { name: 'Молчащий', kind: 'torznab', url: 'http://127.0.0.1:9/api', apiKey: KEY })).json
  undo.unshift(() => api('DELETE', `/api/admin/indexers/${bad.id}`))
  need(mine.priority === 3 && bad.priority === 25, 'у источников есть важность')
  let tested
  for (let i = 0; i < 5; i++) tested = (await api('POST', '/api/admin/indexers/test')).json
  need(tested.find(x => x.id === mine.id)?.ok && !tested.find(x => x.id === bad.id)?.ok, 'проверка всех источников')
  const source = async id => (await get('/api/admin/indexers')).find(x => x.id === id)
  const quiet = await source(bad.id)
  need(quiet.stats.failures === 5 && Date.parse(quiet.pausedUntil) > Date.now() && !(await source(mine.id)).pausedUntil, 'молчащий источник отдыхает после пяти отказов')
  const profile = (await api('POST', '/api/admin/profiles', { name: 'Проверка', heights: [1080, 720], upgradeTo: 1080, langs: ['ru'], maxGbPerHour: 100, words: { ban: ['Hardsub'] } })).json
  undo.unshift(() => api('DELETE', `/api/admin/profiles/${profile.id}`))
  need((await get('/api/admin/profiles')).some(p => p.isDefault) && profile.words.ban[0] === 'Hardsub' && profile.minSeeders === 1, 'профиль качества')

  // ─── Слежение само находит и берёт серию ───
  await publish('Demo Beacon S01E02 720p WEB-DL RUS', own(720, 2))
  await publish('Demo Beacon S01E02 1080p WEB-DL Hardsub', own(1080, 3))
  const follow = (await api('PUT', `/api/titles/${show}/follow`, { mode: 'all', action: 'download', profileId: profile.id })).json
  undo.unshift(async () => {
    for (const t of [show, harbour, comet]) await api('DELETE', `/api/titles/${t}/follow`)
    for (const d of (await get('/api/downloads')).filter(d => [show, harbour, comet].includes(d.titleId))) await api('DELETE', `/api/downloads/${d.id}`)
    for (const b of (await get('/api/admin/blocklist')).filter(b => b.name.startsWith('Demo '))) await api('DELETE', `/api/admin/blocklist/${b.id}`)
  })
  need(follow.mode === 'all' && follow.missing === 2, 'слежение включено, не хватает двух серий')
  const log = kind => get(`/api/admin/history?titleId=${show}`).then(l => l.filter(x => x.kind === kind))
  await until(async () => (await get('/api/downloads')).some(d => d.titleId === show && d.state === 'done'), 30_000, 'серия 2 скачана')
  const episode = async n => (await get(`/api/titles/${show}/episodes?season=1`)).find(e => e.number === n)
  need((await episode(2)).available && (await gap()).episodes.map(e => e.number).join() === '3', 'серия 2 нашлась сама')
  need((await log('taken'))[0].reason.includes('720p') && (await log('found')).some(x => x.reason.includes('Hardsub')), 'журнал объясняет, почему взято и почему нет')
  const files = () => readdirSync(series.path).filter(f => /S01E0\d.*mkv$/.test(f)).map(f => f.replaceAll('.', ' ')).sort().join(' | ')
  need(files() === 'Demo Beacon S01E02 720p WEB-DL RUS mkv', 'файл в медиатеке')
  need((await source(mine.id)).stats.taken === 1, 'источнику засчитана взятая раздача')

  // ─── Лучшая версия той же серии — пока прежнюю смотрят — и новая серия с двумя негодными раздачами ───
  const s = (await api('POST', '/api/playback', { titleId: show, episodeId: (await episode(2)).id, caps })).json
  const ping = () => api('POST', `/api/playback/${s.id}/progress`, { positionMs: 10_000, state: 'playing' })
  await publish('Demo Beacon S01E03 1080p WEB-DL Dead', own(1080, 4), { seeders: 900, dead: true })
  await publish('Demo Beacon S01E03 1080p WEB-DL Broken', randomBytes(8 << 20), { seeders: 90 })
  await publish('Demo Beacon S01E03 1080p WEB-DL', own(1080, 5))
  await publish('Demo Beacon S01E02 1080p WEB-DL RUS', own(1080, 6))
  await until(async () => { await ping(); return (await get('/api/admin/blocklist')).filter(b => b.name.startsWith('Demo Beacon S01E03')).length === 2 }, 60_000, 'обе негодные раздачи в чёрном списке')
  await until(async () => { await ping(); return files().includes('S01E03 1080p WEB-DL mkv') && files().includes('S01E02 1080p') }, 40_000, 'серия 3 скачана со следующей раздачи, у серии 2 — новая версия')
  const black = await get('/api/admin/blocklist')
  console.log('  ' + black.map(b => `${b.name}: ${b.reason}`).join('\n  '))
  await sleep(5000)
  need(files().includes('S01E02 720p'), 'прежний файл на месте, пока его смотрят')
  need(!files().includes('Broken'), 'битый файл убран')
  await api('DELETE', `/api/playback/${s.id}`)
  await until(async () => (await log('upgraded')).length, 20_000, 'замена на лучшую')
  need(files() === 'Demo Beacon S01E02 1080p WEB-DL RUS mkv | Demo Beacon S01E03 1080p WEB-DL mkv', 'после просмотра осталась лучшая версия')
  need(existsSync(join(dir, `${names[0]}.mkv`)), 'файл, добавленный руками, не тронут')
  const now = (await get(`/api/titles/${show}`)).follow
  need(now.missing === 0 && now.lastResult && Date.parse(now.nextAt) > Date.now() - 5000 && !(await gap()), 'всё вышедшее есть')
  const again = await api('POST', `/api/titles/${show}/follow/search`).then(r => r.json, e => ({ message: String(e), taken: [] }))
  need(again.taken.length === 0 && again.message, `поиск вручную: ${again.message}`)

  // ─── Раздача, которую дополнили новой серией ───
  const parts = n => Array.from({ length: n }, (_, i) => ({ path: `Demo Harbour - S01E0${i + 1}.mkv`, data: own(1080, 10 + i) }))
  await publish('Demo Harbour / Сезон 1 / Серии 1 из 2 [2024, WEB-DL 1080p] RUS', parts(1))
  await api('PUT', `/api/titles/${harbour}/follow`, { mode: 'all', action: 'watch', profileId: profile.id })
  const opened = async () => (await get('/api/downloads')).filter(d => d.titleId === harbour)
  await until(async () => (await opened()).length === 1, 20_000, 'первая серия открыта')
  shelf.splice(shelf.findIndex(x => x.title.startsWith('Demo Harbour')), 1)
  await publish('Demo Harbour / Сезон 1 / Серии 1-2 из 2 [2024, WEB-DL 1080p] RUS', parts(2))
  await until(async () => (await get(`/api/titles/${harbour}/episodes?season=1`)).every(e => e.available) && (await opened()).length === 1, 30_000, 'дополненная раздача на месте прежней').catch(async e => {
    console.log('  ' + (await get(`/api/admin/history?titleId=${harbour}`)).map(x => `${x.kind} ${x.name ?? ''} ${x.release ?? ''}: ${x.reason}`).join('\n  '))
    console.log('  открыто: ' + JSON.stringify((await opened()).map(d => [d.name, d.state, d.files?.length])))
    console.log('  серии: ' + JSON.stringify((await get(`/api/titles/${harbour}/episodes?season=1`)).map(x => [x.number, x.available])))
    throw e
  })
  const renewed = await opened()
  need(renewed[0].state === 'watch' && renewed[0].files.length === 2, 'дополненную раздачу сервер узнал и взял вместо прежней')

  // ─── Заявка зрителя ───
  const token = randomBytes(32).toString('base64url')
  const viewer = sql(`INSERT INTO users (name, roles) VALUES ('Проверочный зритель', '{viewer}') RETURNING id;`)
  undo.unshift(async () => { sql(`DELETE FROM users WHERE id = :'id';`, { id: viewer }) })
  sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode(:'hash', 'hex'), :'id', 'Проверка', 'web', now() + interval '10 minutes');`,
    { id: viewer, hash: createHash('sha256').update(token).digest('hex') })
  const as = async (method, path, body) => {
    const r = await fetch(base + path, { method, headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
    return { status: r.status, json: await r.json().catch(() => null) }
  }
  const asked = (await as('POST', '/api/requests', { titleId: comet, note: 'Хочу про комету' })).json
  need(asked.state === 'pending' && asked.title.id === comet && asked.user.id === viewer, 'зритель подал заявку')
  const denied = await Promise.all([as('POST', `/api/requests/${asked.id}/approve`, { action: 'watch' }), as('PUT', `/api/titles/${comet}/follow`, { mode: 'all', action: 'watch' }), as('GET', '/api/missing'), as('GET', '/api/admin/history')])
  need(denied.every(r => r.status === 403), 'решать, следить и читать журнал зрителю нельзя')
  need((await as('GET', `/api/titles/${show}`)).json.follow === null && (await as('GET', '/api/calendar')).status === 200, 'слежения зритель не видит, календарь — видит')
  need((await get('/api/requests?state=pending')).some(r => r.id === asked.id) && (await get(`/api/titles/${comet}`)).request.id === asked.id, 'админ видит заявку')
  await publish('Demo Comet 2021 1080p WEB-DL', own(1080, 7))
  const ok = (await api('POST', `/api/requests/${asked.id}/approve`, { action: 'watch', profileId: profile.id })).json
  need(ok.state === 'approved' && (await get(`/api/titles/${comet}`)).follow.action === 'watch', 'заявка одобрена, за фильмом следят')
  await until(async () => (await as('GET', '/api/requests')).json.find(r => r.id === asked.id)?.state === 'available', 30_000, 'заявка исполнена')
  need((await get('/api/downloads')).find(d => d.titleId === comet)?.state === 'watch', 'фильм открыт для просмотра, а не скачан')
  need((await as('POST', '/api/requests', { titleId: comet })).status === 400, 'то, что уже есть, просить незачем')
  const other = (await as('POST', '/api/requests', { titleId: show, seasons: [2] })).json
  const no = (await api('POST', `/api/requests/${other.id}/decline`, { reason: 'Второго сезона ещё нет' })).json
  // ─── Друг: сам выбирает раздачу и смотрит, но сервером не распоряжается ───
  sql(`UPDATE users SET roles = '{finder,viewer}' WHERE id = :'id';`, { id: viewer })
  const choice = (await as('GET', `/api/titles/${show}/releases?season=1`)).json.items
  need(choice.length > 1 && choice[0].source.startsWith('release:'), `другу виден список раздач: ${choice.length}`)
  const one = { source: choice[0].source, titleId: show, season: 1 }
  const refused = await Promise.all([as('POST', '/api/downloads', { ...one, keep: true }), as('POST', '/api/downloads', { ...one, keep: false, titleId: undefined }), as('POST', '/api/downloads', { ...one, keep: false, source: 'magnet:?xt=urn:btih:0000000000000000000000000000000000000000' }), as('POST', '/api/downloads/inspect', { source: one.source }), as('GET', '/api/releases?q=demo'), as('POST', `/api/requests/${other.id}/approve`, { action: 'watch' }), as('GET', `/api/admin/titles/${show}/releases`)])
  need(refused.every(r => r.status === 403), `скачать насовсем, открыть свою ссылку и решить заявку нельзя: ${refused.map(r => r.status)}`)
  const chosen = await as('POST', '/api/downloads', { ...one, keep: false })
  need(chosen.status === 200 && !chosen.json.keep, 'выбранная раздача открылась')
  const theirs = (await as('GET', '/api/downloads')).json
  const others = (await get('/api/downloads')).filter(d => !theirs.some(t => t.id === d.id))
  need(theirs.length <= 1 && others.length > 0, 'чужих загрузок друг не видит')
  const spare = others[0].id
  need((await Promise.all([as('DELETE', `/api/downloads/${chosen.json.id}`), as('DELETE', `/api/downloads/${spare}`), as('POST', `/api/downloads/${spare}/keep`), as('POST', `/api/downloads/${spare}/pause`)])).every(r => r.status === 403), 'и управлять загрузками не может')
  const ep = (await as('GET', `/api/titles/${show}/episodes?season=1`)).json.find(e => e.available)
  const seen = await as('POST', '/api/playback', { titleId: show, episodeId: ep.id, caps: { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 1080, maxChannels: 2, ass: true } })
  need(seen.status === 200, 'и сразу смотрит')
  sql(`UPDATE users SET roles = '{viewer}' WHERE id = :'id';`, { id: viewer })
  need((await as('GET', `/api/titles/${show}/releases?season=1`)).status === 403, 'забрали право — списка раздач больше нет')
  need(no.state === 'declined' && no.reason && (await as('DELETE', `/api/requests/${other.id}`)).status === 204, 'отказ с причиной, свою заявку можно убрать')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(e => { failed = true; console.error('✗ уборка:', e.message) })
for (const l of labs) l.close()
web.close()
rmSync(tmp, { recursive: true })
process.exit(failed ? 1 : 0)
