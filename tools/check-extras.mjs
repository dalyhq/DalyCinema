#!/usr/bin/env node
// Доступ по возрасту и медиатекам, подборки, свои субтитры, уведомления, вебхуки и совместный просмотр на живом сервере, без интернета.
// Нужны медиатеки фильмов и сериалов, ffmpeg и psql — завести зрителей. Для вебхуков серверу нужна настройка
// DALYCINEMA_WEBHOOKS_HOME=true: они идут на свой приёмник на 127.0.0.1. Всё созданное убирается.
//   node tools/check-extras.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import net from 'node:net'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { client, env, need, people, root, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const today = new Date().toISOString().slice(0, 10)

const undo = []
const person = people(base, undo)

/** Участник комнаты со своими часами: `skew` — на сколько они врут. */
async function sit(room, headers, skew = 0) {
  const clock = () => Date.now() + skew
  const ws = new WebSocket(`${base.replace('http', 'ws')}/api/rooms/${room}/live`, { headers })
  const me = { ws, rooms: [], say: m => ws.send(JSON.stringify(m)), closed: false }
  let diff = 0
  ws.addEventListener('message', (e) => {
    const m = JSON.parse(e.data)
    if (m.type === 'room') me.rooms.push(m.room)
    if (m.type === 'pong') diff = Date.parse(m.now) - (m.t + clock()) / 2
  })
  ws.addEventListener('close', () => { me.closed = true })
  await new Promise((ok, no) => { ws.addEventListener('open', ok); ws.addEventListener('error', () => no(new Error('связь с комнатой не открылась'))) })
  me.now = () => me.rooms.at(-1)
  me.position = () => { const r = me.now(); return r.positionMs + (r.state === 'playing' ? clock() + diff - Date.parse(r.at) : 0) }
  me.say({ type: 'ping', t: clock() })
  await quick(() => me.now() && diff !== 0, 'первое состояние комнаты')
  return me
}
/** То же, что until, но для того, что происходит за миллисекунды. */
async function quick(check, what, ms = 3000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(10)) if (check()) return
  throw new Error(`не дождались: ${what}`)
}

const clip = join(tmp, 'clip.mkv')
writeFileSync(join(tmp, 'a.srt'), '1\n00:00:01,000 --> 00:00:05,000\nОгни в порту\n')
execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=24:d=60', '-f', 'lavfi', '-i', 'sine=d=60', '-i', join(tmp, 'a.srt'), '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '48', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-c:s', 'srt', '-metadata:s:a:0', 'language=rus', '-metadata:s:s:0', 'language=rus', clip])
const picture = (color, name) => { const to = join(tmp, name); execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `color=${color}:s=400x600`, '-frames:v', '1', to]); return readFileSync(to) }
// Одинаковые файлы сканер мог бы счесть переименованными
const video = n => Buffer.concat([readFileSync(clip), Buffer.from([0xec, 0x80 + n]), Buffer.alloc(n)])
const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }

let failed = false
try {
  const api = await client(base)
  const get = async p => (await api('GET', p)).json
  const libs = await get('/api/admin/libraries')
  const [series, movies] = ['series', 'movies'].map(k => libs.find(l => l.kind === k))
  need(series && movies, 'есть медиатеки сериалов и фильмов')
  const scan = async () => {
    const from = Date.now()
    for (const l of [series, movies]) await api('POST', `/api/admin/libraries/${l.id}/scan`)
    await until(async () => (await get('/api/admin/libraries')).filter(l => [series.id, movies.id].includes(l.id)).every(l => Date.parse(l.lastScanAt) > from), 30_000, 'медиатеки просмотрены')
  }

  // ─── Каталог: взрослый фильм и взрослый сериал, детский фильм и фильм без метки ───
  const tag = randomBytes(3).toString('hex')
  const film = (name, age, n) => {
    const dir = join(movies.path, `${name} (2021) [${tag}]`)
    undo.push(async () => rmSync(dir, { recursive: true, force: true }))
    mkdirSync(dir)
    writeFileSync(join(dir, `${name} (2021).mkv`), video(n))
    writeFileSync(join(dir, 'poster.jpg'), picture(['navy', 'teal', 'olive'][n], `${n}.jpg`))
    writeFileSync(join(dir, 'movie.nfo'), `<movie><title>${name}</title><plot>Проверка.</plot><year>2021</year>${age ? `<mpaa>${age}</mpaa>` : ''}<genre>Проверка ${name}</genre><premiered>${today}</premiered><runtime>1</runtime><actor><name>Актёр ${name}</name><role>Он</role></actor><set><name>Демо ${tag}</name></set></movie>`)
    return dir
  }
  film('Demo Lantern', 'Rated R for violence', 0)
  const meadow = film('Demo Meadow', '6+', 1)
  film('Demo Nameless', '', 2)
  const show = join(series.path, `Demo Orchard (2024) [${tag}]`)
  undo.push(async () => rmSync(show, { recursive: true, force: true }), scan)
  mkdirSync(show)
  writeFileSync(join(show, 'tvshow.nfo'), '<tvshow><title>Demo Orchard</title><plot>Проверка.</plot><year>2024</year><mpaa>TV-MA</mpaa><runtime>1</runtime><status>Returning Series</status></tvshow>')
  const addEpisode = n => {
    writeFileSync(join(show, `Demo Orchard - S01E0${n}.mkv`), video(10 + n))
    writeFileSync(join(show, `Demo Orchard - S01E0${n}.nfo`), `<episodedetails><title>Яблоня ${n}</title><plot>…</plot><season>1</season><episode>${n}</episode><aired>${today}</aired></episodedetails>`)
  }
  addEpisode(1)
  addEpisode(2)
  await scan()
  const find = async q => (await until(async () => (await get(`/api/titles?q=${encodeURIComponent(q)}`)).items[0], 15_000, q)).id
  const [adult, kids, nameless, orchard] = [await find('Demo Lantern'), await find('Demo Meadow'), await find('Demo Nameless'), await find('Demo Orchard')]
  for (const t of [adult, kids, nameless, orchard]) undo.unshift(() => api('DELETE', `/api/admin/titles/${t}`))
  const page = await until(async () => { const t = await get(`/api/titles/${adult}`); return t.ageRating && t.poster && t.versions[0]?.subtitles.length && t }, 15_000, 'описание взрослого фильма')
  const kidsPage = await until(async () => { const t = await get(`/api/titles/${kids}`); return t.ageRating && t.poster && t.versions.length && t }, 15_000, 'описание детского фильма')
  await until(async () => (await get(`/api/titles/${orchard}`)).ageRating && (await get(`/api/titles/${orchard}/episodes`)).length === 2, 15_000, 'описание сериала')
  const [first] = await get(`/api/titles/${orchard}/episodes`)

  // ─── Подборки ───
  const collect = async (title, shared, who = api) => (await who('POST', '/api/collections', { title, shared })).json
  const all = await collect('Проверка: общая', true)
  const own = await collect('Проверка: своя', false)
  for (const c of [all, own]) undo.unshift(() => api('DELETE', `/api/collections/${c.id}`))
  for (const t of [adult, kids, orchard]) await api('PUT', `/api/collections/${all.id}/titles/${t}`)
  await api('PUT', `/api/collections/${all.id}/titles/${kids}`)
  const order = async () => (await get(`/api/collections/${all.id}`)).items.map(t => t.id).join()
  need(await order() === [adult, kids, orchard].join(), 'тайтлы — в порядке добавления, без повторов')
  const sorted = (await api('PATCH', `/api/collections/${all.id}`, { title: 'Проверка: порт', order: [orchard, kids] })).json
  need(sorted.title === 'Проверка: порт' && sorted.count === 3 && sorted.posters.length === 2 && await order() === [orchard, kids, adult].join(), 'переставлены; о ком не сказано — в конце')
  const having = async t => (await get(`/api/collections?title=${t}`)).filter(c => c.has).map(c => c.id)
  need((await having(kids)).includes(all.id) && !(await having(kids)).includes(own.id) && !('has' in (await get('/api/collections'))[0]), 'видно, в каких подборках уже есть тайтл')
  const friend = person('Проверка: друг', 'viewer')
  const theirs = (await friend('GET', '/api/collections')).json
  need(theirs.find(c => c.id === all.id)?.mine === false && !theirs.some(c => c.id === own.id), 'другому видна только общая')
  const no = [
    [403, 'PATCH', `/api/collections/${all.id}`, { title: 'Моя' }], [403, 'DELETE', `/api/collections/${all.id}`], [403, 'PUT', `/api/collections/${all.id}/titles/${nameless}`], [403, 'DELETE', `/api/collections/${all.id}/titles/${kids}`],
    [404, 'GET', `/api/collections/${own.id}`], [404, 'PATCH', `/api/collections/${own.id}`, { shared: true }], [404, 'DELETE', `/api/collections/${own.id}`], [400, 'POST', '/api/collections', { title: ' ' }],
  ]
  for (const [status, method, path, body] of no) need((await friend(method, path, body)).status === status, `${method} ${path.replace(/[0-9a-f-]{36}/g, '…')} чужому — ${status}`)
  const lent = await collect('Проверка: друга', true, friend)
  await friend('PUT', `/api/collections/${lent.id}/titles/${kids}`)
  await api('DELETE', `/api/collections/${lent.id}/titles/${kids}`)
  need((await friend('GET', `/api/collections/${lent.id}`)).json.count === 0, 'общую подборку правит и админ')
  await Promise.all([adult, kids, nameless, orchard].map(t => friend('PUT', `/api/collections/${lent.id}/titles/${t}`)))
  need((await friend('GET', `/api/collections/${lent.id}`)).json.items.length === 4, 'одновременные добавления не теряются')

  // ─── Свои субтитры ───
  const loader = person('Проверка: переводчик', 'downloader')
  const put = async (text, query = '', who = loader) => who('POST', `/api/versions/${kidsPage.versions[0].id}/subtitles${query}`, text)
  const srt = Buffer.from('1\r\n00:00:02,000 --> 00:00:04,000\r\n', 'latin1')
  const cp1251 = Buffer.concat([srt, Buffer.from([0xcc, 0xe0, 0xff, 0xea]), Buffer.from('\r\n')]) // «Маяк»
  const own1 = (await put(cp1251, '?lang=rus&title=%D0%9C%D0%BE%D0%B8')).json
  need(own1.uploaded && own1.external && own1.format === 'srt' && own1.lang === 'ru' && own1.title === 'Мои' && own1.offsetMs === 0, 'srt загружен')
  const own2 = (await put('[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Причал\n')).json
  const own3 = (await put('WEBVTT\n\n00:01.000 --> 00:02.000\nHarbor\n', '?lang=en')).json
  need(own2.format === 'ass' && own2.lang === null && own3.format === 'vtt', 'ass и vtt — тоже')
  const spoiled = await Promise.all([['просто текст'], ['#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:1/x\n'], [cp1251, '?lang=zz'], [Buffer.alloc((5 << 20) + 1, 65)]].map(a => put(...a)))
  need(spoiled.every(r => r.status === 400) && (await put(cp1251, '', friend)).status === 403, 'не субтитры и больше 5 МБ не принимаются, зритель не загружает')
  const shift = (who, ms, track = own1.id) => who('PUT', `/api/versions/${kidsPage.versions[0].id}/subtitle-offset`, { trackId: track, ms })
  need((await shift(friend, 1500)).status === 204 && (await shift(friend, 700_000)).status === 400 && (await shift(friend, 1, page.versions[0].subtitles[0].id)).status === 404, 'сдвиг сохранён, чужая дорожка — 404')
  const subs = async who => (await who('GET', `/api/titles/${kids}`)).json.versions[0].subtitles
  need((await subs(friend)).find(s => s.id === own1.id).offsetMs === 1500 && (await subs(loader)).find(s => s.id === own1.id).offsetMs === 0, 'сдвиг у каждого свой')
  const readBack = async () => {
    const play = (await friend('POST', '/api/playback', { titleId: kids, caps, subtitleTrackId: own1.id })).json
    const [a, b] = [own1, own2].map(o => play.subtitles.find(s => s.id === o.id))
    const texts = [await friend('GET', a.vttUrl), await friend('GET', b.assUrl), await friend('GET', b.vttUrl)].map(r => r.text)
    await friend('DELETE', `/api/playback/${play.id}`)
    return texts[0].includes('Маяк') && texts[0].includes('00:02.000') && texts[1].includes('Dialogue') && texts[2].includes('Причал') && a.offsetMs === 1500
  }
  need(await readBack(), 'плеер получает их в UTF-8 и без сдвига')
  const reel = join(meadow, 'Demo Meadow (2021).mkv')
  utimesSync(reel, new Date(), new Date())
  await scan()
  renameSync(reel, join(meadow, 'Demo Meadow (2021) 720p.mkv'))
  await scan()
  need((await subs(friend)).filter(s => s.uploaded).length === 3 && await readBack(), 'пережили изменение файла и переименование')
  const inner = (await subs(friend)).find(s => !s.uploaded)
  need((await loader('DELETE', `/api/subtitles/${inner.id}`)).status === 404 && (await friend('DELETE', `/api/subtitles/${own3.id}`)).status === 403, 'дорожку самого файла удалить нельзя, зрителю — никакую')
  need((await loader('DELETE', `/api/subtitles/${own3.id}`)).status === 204 && !(await subs(friend)).some(s => s.id === own3.id), 'загруженная удалена')
  const adultSubs = (await loader('POST', `/api/versions/${page.versions[0].id}/subtitles`, cp1251)).json

  // ─── Смотреть вместе ───
  const [, second] = await get(`/api/titles/${orchard}/episodes`)
  const room = (await friend('POST', '/api/rooms', { titleId: orchard, episodeId: first.id })).json
  need(room.state === 'paused' && room.host.id === friend.id && room.episode.id === first.id && room.title.id === orchard && !room.people.length, 'комната открыта')
  need((await loader('GET', '/api/rooms')).json.some(r => r.id === room.id) && (await friend('POST', '/api/rooms', { titleId: orchard, episodeId: orchard })).status === 404, 'она в списке; чужая серия не годится')
  const cookie = `dc_session=${loader.token}`
  const alien = await sit(room.id, { cookie, origin: 'https://evil.example' }).then(() => false, () => true)
  need(alien && (await fetch(`${base}/api/rooms/${room.id}/live`)).status === 401, 'с чужого сайта и без входа не пускает')
  const a = await sit(room.id, { authorization: `Bearer ${friend.token}` })
  // Часы второго спешат на минуту
  let b = await sit(room.id, { cookie, origin: env.DALYCINEMA_PUBLIC_URL }, 60_000)
  const both = (check, what) => quick(() => [a, b].every(x => check(x.now())), what)
  for (const x of [a, b]) x.say({ type: 'ready', ready: true })
  await both(r => r.people.length === 2 && r.people.every(p => p.ready), 'оба готовы')
  a.say({ type: 'play', positionMs: 10_000 })
  await both(r => r.state === 'playing', 'играет у обоих')
  await sleep(1500)
  const [pa, pb] = [a.position(), b.position()]
  need(Math.abs(pa - pb) < 300 && Math.abs(pa - 11_500) < 300, `позиции сходятся: разница ${Math.round(Math.abs(pa - pb))} мс`)
  b.say({ type: 'ready', ready: false })
  await both(r => r.state === 'paused', 'пауза на буфер')
  const stood = a.position()
  await sleep(500)
  need(a.position() === stood && b.position() === stood, 'у одного кончился буфер — стоят оба')
  b.say({ type: 'ready', ready: true })
  await both(r => r.state === 'playing' && r.positionMs === stood, 'продолжили с того же места')
  a.say({ type: 'pause', positionMs: 20_000 })
  b.say({ type: 'seek', positionMs: 30_000 })
  await sleep(300)
  need(JSON.stringify([a.now().state, a.now().positionMs, a.now().at]) === JSON.stringify([b.now().state, b.now().positionMs, b.now().at]) && a.now().state === 'paused', 'нажали одновременно — итог один на всех')

  const sound = (await friend('POST', '/api/playback', { titleId: orchard, episodeId: first.id, caps })).json
  a.say({ type: 'audio', audioTrackId: orchard })
  a.say({ type: 'audio', audioTrackId: sound.version.audio[0].id })
  await both(r => r.audio?.id === sound.version.audio[0].id && r.audio.lang === 'ru' && r.audio.by === 'Проверка: друг', 'озвучку выбрал один — она у обоих')
  need(a.now().positionMs === 30_000 || a.now().positionMs === 20_000, 'место от смены озвучки не сдвинулось')
  await friend('DELETE', `/api/playback/${sound.id}`)

  const stay = b.now().positionMs
  b.say({ type: 'rate', rate: 1.5 })
  await both(r => r.rate === 1.5 && r.rateBy === loader.id && r.positionMs === stay, 'скорость выбрал один — она у обоих, место то же')
  b.say({ type: 'rate', rate: 'быстро' })
  b.say({ type: 'rate', rate: 99 })
  await both(r => r.rate === 2, 'запредельная скорость ограничена')
  a.say({ type: 'play', positionMs: 30_000 })
  await both(r => r.state === 'playing', 'играет вдвое быстрее')
  await sleep(1000)
  a.say({ type: 'rate', rate: 1 })
  await both(r => r.rate === 1, 'скорость вернули')
  need(Math.abs(a.now().positionMs - 32_000) < 400, `за секунду прошли две: ${a.now().positionMs - 30_000} мс`)
  a.say({ type: 'pause', positionMs: 30_000 })
  await both(r => r.state === 'paused', 'пауза')

  // Открыл связь и ничего не читает
  const { hostname, port } = new URL(base)
  const lazy = net.connect(Number(port), hostname)
  lazy.on('error', () => {})
  lazy.write(`GET /api/rooms/${room.id}/live HTTP/1.1\r\nHost: ${hostname}\r\nAuthorization: Bearer ${friend.token}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: ${randomBytes(16).toString('base64')}\r\n\r\n`)
  lazy.pause()
  await both(r => !r.people.find(p => p.id === friend.id).ready, 'медленный подключился')
  for (let n = 1; n <= 3000; n++) a.say({ type: 'seek', positionMs: n })
  const sent = Date.now()
  await quick(() => b.now().positionMs === 3000, 'последнее состояние')
  need(Date.now() - sent < 2000, `медленный участник других не задерживает: ${Date.now() - sent} мс`)
  lazy.destroy()
  await both(r => r.people.every(p => p.ready), 'пропавший вышел')

  b.say({ type: 'episode', episodeId: orchard })
  b.say({ type: 'episode', episodeId: second.id })
  a.say({ type: 'episode', episodeId: second.id })
  await both(r => r.episode.id === second.id && r.positionMs === 0 && r.state === 'paused', 'серия сменилась')
  a.say({ type: 'ready', ready: true })
  const held = Date.now()
  await quick(() => a.now().state === 'playing', 'ждать перестали', 17_000)
  need(Date.now() - held > 13_000, 'второго подождали 15 секунд и продолжили без него')
  b.ws.close()
  await quick(() => a.now().people.length === 1, 'вышедший исчез')
  need((await loader('GET', `/api/rooms/${room.id}`)).json.state === 'playing', 'фильм без него идёт')
  b = await sit(room.id, { cookie, origin: env.DALYCINEMA_PUBLIC_URL })
  need(b.now().audio?.id === sound.version.audio[0].id, 'вошедший сразу знает общую озвучку')
  need(b.now().state === 'playing' && Math.abs(a.position() - b.position()) < 300, 'вернулся — и сразу там же, остальных не остановил')
  await api('PATCH', `/api/admin/users/${loader.id}`, { maxAge: 12 })
  await quick(() => b.closed, 'связь закрыта')
  need((await loader('GET', `/api/rooms/${room.id}`)).status === 404 && !(await loader('GET', '/api/rooms')).json.length && !a.closed, 'тайтл закрыли — из комнаты вывели')
  await api('PATCH', `/api/admin/users/${loader.id}`, { maxAge: null })
  need((await loader('DELETE', `/api/rooms/${room.id}`)).status === 403 && (await friend('DELETE', `/api/rooms/${room.id}`)).status === 204, 'закрывает комнату только создатель')
  await quick(() => a.closed, 'связь закрыта у всех')
  need((await friend('GET', `/api/rooms/${room.id}`)).status === 404, 'закрытая комната — 404')
  const secret = (await api('POST', '/api/rooms', { titleId: adult })).json
  undo.unshift(() => api('DELETE', `/api/rooms/${secret.id}`))

  // ─── Доступ: возраст ───
  const child = person('Проверка: ребёнок', 'viewer,downloader')
  need((await child('GET', `/api/titles/${adult}`)).status === 200, 'без ограничений виден и взрослый фильм')
  await child('PUT', `/api/titles/${adult}/list`)
  sql(`INSERT INTO notifications (user_id, kind, title_id) VALUES (:'child', 'available', :'title');`, { child: child.id, title: adult })
  const childList = await collect('Проверка: ребёнка', false, child)
  await child('PUT', `/api/titles/${adult}/watched`, { watched: true })
  const mine = (await child('POST', '/api/playback', { titleId: adult, caps })).json
  const media = [`${mine.url}`, mine.subtitles[0].vttUrl, `/api/playback/${mine.id}/board/0.jpg`]
  need((await child('GET', media[0])).status === 200 && (await child('GET', media[1])).text.includes('Огни в порту'), 'просмотр начат')
  const limit = (who, body) => api('PATCH', `/api/admin/users/${who.id}`, body).then(r => r.json)
  const bounded = await limit(child, { maxAge: 12 })
  need(bounded.maxAge === 12 && bounded.libraryIds === null, 'админ ограничил возраст')

  const T = `/api/titles/${adult}`
  const S = `/api/titles/${orchard}`
  const hidden = [
    ['GET', T], ['GET', S], ['GET', `${T}/episodes`], ['GET', `${S}/episodes`], ['GET', `${T}/similar`], ['GET', `${T}/versions`], ['GET', `${S}/versions?episode=${first.id}`],
    ['PUT', `${T}/prefs`, {}], ['PUT', `${T}/list`], ['DELETE', `${T}/list`], ['PUT', `${T}/rating`, { value: 1 }], ['PUT', `${T}/watched`, { watched: true }], ['DELETE', `/api/continue/${adult}`],
    ['GET', `${T}/friends`], ['PUT', `${T}/wait`], ['DELETE', `${T}/wait`], ['GET', `${T}/anime`], ['PUT', `${T}/status`, { status: 'watching' }], ['PUT', `${T}/score`, { score: 9 }], ['GET', `${T}/torrent`], ['GET', `${T}/glance`], ['GET', `${T}/soundtrack`], ['GET', `${T}/recall`], ['GET', `${T}/releases/look`], ['GET', `${T}/releases`], ['GET', `${T}/releases/live`], ['GET', `/api/plugins/actions?title=${adult}`], ['GET', `${T}/follow`], ['PUT', `${T}/follow`, { mode: 'all', action: 'watch' }], ['DELETE', `${T}/follow`], ['POST', `${T}/follow/search`],
    ['POST', '/api/playback', { titleId: adult, caps }], ['POST', '/api/playback', { titleId: orchard, episodeId: first.id, caps }],
    ['PUT', `/api/collections/${childList.id}/titles/${adult}`], ['POST', `/api/versions/${page.versions[0].id}/subtitles`, cp1251], ['DELETE', `/api/subtitles/${adultSubs.id}`],
    ['PUT', `/api/versions/${page.versions[0].id}/subtitle-offset`, { trackId: adultSubs.id, ms: 1 }], ['POST', '/api/rooms', { titleId: adult }], ['GET', `/api/rooms/${secret.id}`], ['GET', `/api/rooms/${secret.id}/live`], ['DELETE', `/api/rooms/${secret.id}`], ['POST', '/api/requests', { titleId: adult }], ['POST', '/api/downloads', { source: 'x', titleId: adult }],
    ['GET', page.poster], ['GET', `${page.poster}?w=160`], ...media.map(m => ['GET', m]), ['POST', `/api/playback/${mine.id}/progress`, { positionMs: 1, state: 'playing' }],
  ]
  for (const [method, path, body] of hidden) {
    const { status } = await child(method, path, body)
    if (status !== 404) throw new Error(`скрытое ответило ${status}: ${method} ${path}`)
  }
  // Новый маршрут с id тайтла обязан попасть в список выше
  const source = readdirSync(join(root, 'crates/server/src/routes'), { recursive: true }).filter(f => f.endsWith('.rs')).map(f => readFileSync(join(root, 'crates/server/src/routes', f), 'utf8')).join('\n')
  const routes = new Set([...source.matchAll(/"(\/api\/titles\/\{id\}[^"]*)"/g)].map(m => m[1]))
  const tried = new Set(hidden.map(([, p]) => p.split('?')[0].replace(adult, '{id}').replace(orchard, '{id}')))
  const missed = [...routes].filter(r => !tried.has(r))
  need(routes.size > 10 && !missed.length, `взрослое по прямому адресу — 404: ${hidden.length} запросов, все маршруты тайтла${missed.length ? `, кроме ${missed.join(', ')}` : ''}`)
  need((await child('GET', `/api/titles/${nameless}`)).status === 404, 'фильм без метки скрыт')
  const seen = (await child('GET', `/api/titles/${kids}`)).json
  need(seen.id === kids && (await child('GET', kidsPage.poster)).status === 200, 'детский фильм виден вместе с постером')
  need((await child('POST', '/api/playback', { titleId: kids, caps })).status === 200, 'и включается')

  const lists = ['/api/home', '/api/home?section=movies', '/api/home?section=series', '/api/titles?limit=200', '/api/titles?q=Demo', '/api/titles?inList=true', '/api/genres', '/api/search?q=Demo', '/api/search?q=Demo%20Lantern', '/api/search?q=Demo%20Lantrn',
    '/api/search?q=%D0%AF%D0%B1%D0%BB%D0%BE%D0%BD%D1%8F', '/api/search?q=%D0%90%D0%BA%D1%82%D1%91%D1%80%20Demo', '/api/calendar', '/api/missing', '/api/history', '/api/stats', '/api/requests', '/api/downloads', '/api/collections', `/api/collections/${all.id}`, '/api/notifications', '/api/rooms', '/api/explore', '/api/explore?section=movies', '/api/explore/trending', '/api/discover?q=Demo%20Lantern', `/api/titles/${kids}/similar`, `/api/titles/${kids}`]
  for (const path of lists) {
    const r = await child('GET', path)
    const leak = [adult, nameless, orchard, 'Lantern', 'Orchard', 'Nameless', 'Яблоня'].find(x => r.text.includes(x))
    if (r.status !== 200 || leak) throw new Error(`${path}: ${r.status}, скрытое в ответе: ${leak && r.text.slice(Math.max(0, r.text.indexOf(leak) - 150), r.text.indexOf(leak) + 60)}`)
  }
  const who = page.cast[0].id
  need((await child('GET', `/api/people/${who}`)).json.titles.length === 0, `в списках скрытого нет: ${lists.length} маршрутов и страница актёра`)
  need((await child('GET', '/api/collections')).json.find(c => c.id === all.id).count === 1, 'в общей подборке ограниченному виден один тайтл из трёх')
  need((await get('/api/titles?q=Demo%20Lantern')).items.length === 1 && (await api('GET', T)).json.id === adult, 'админа ограничения не касаются')
  sql(`UPDATE users SET idp_admin = true WHERE id = :'id';`, { id: child.id })
  need((await child('GET', T)).status === 200, 'и админа с daly.rest — тоже')
  sql(`UPDATE users SET idp_admin = false WHERE id = :'id';`, { id: child.id })

  // ─── Доступ: медиатеки ───
  await limit(child, { maxAge: null, libraryIds: [series.id] })
  need((await child('GET', T)).status === 404 && (await child('GET', S)).status === 200, 'открыта только медиатека сериалов')
  need((await child('GET', '/api/libraries')).json.map(l => l.id).join() === series.id, 'чужих медиатек не видно')
  const wrong = await Promise.all([{ maxAge: 7 }, { libraryIds: [adult] }].map(b => limit(child, b).then(() => 200, e => Number(String(e).match(/: (\d+) /)?.[1]))))
  need(wrong.every(s => s === 400) && (await child('PATCH', `/api/admin/users/${child.id}`, { maxAge: null })).status === 403, 'неверное не принимается, себе ограничения не снять')
  await limit(child, { libraryIds: null })
  need((await child('GET', T)).status === 200, 'ограничения сняты')

  // ─── Уведомления и вебхуки ───
  const got = []
  const receiver = http.createServer(async (q, s) => {
    let text = ''
    for await (const c of q) text += c
    got.push({ path: q.url, body: JSON.parse(text) })
    if (q.url.includes('silent')) return
    if (q.url.includes('moved')) { s.writeHead(307, { location: '/stolen' }).end(); return }
    s.writeHead(q.url.includes('broken') ? 500 : 204).end()
  }).listen(0, '127.0.0.1')
  await new Promise(r => receiver.once('listening', r))
  undo.push(async () => { receiver.close(); receiver.closeAllConnections() })
  const events = ['episode', 'available', 'request', 'approved', 'declined', 'problem']
  const hook = async (name, body = {}) => {
    const h = (await api('POST', '/api/admin/webhooks', { name, url: `http://127.0.0.1:${receiver.address().port}/${name}/secret-${tag}`, format: 'json', events, ...body })).json
    undo.unshift(() => api('DELETE', `/api/admin/webhooks/${h.id}`))
    return h
  }
  const heard = (name, kind) => got.filter(g => g.path.startsWith(`/${name}/`) && (!kind || g.body.kind === kind))
  const good = await hook('good')
  const silent = await hook('silent')
  const broken = await hook('broken', { events: ['request'] })
  const moved = await hook('moved', { events: [] })
  const discord = await hook('discord', { format: 'discord', events: [] })
  const telegram = await hook('telegram', { format: 'telegram', chatId: '42', events: [] })
  need(good.url === '127.0.0.1' && !(await api('GET', '/api/admin/webhooks')).text.includes(`secret-${tag}`), 'адрес вебхука наружу не отдаётся')
  const refused = await Promise.all([{ url: 'ftp://hooks.example/x' }, { name: '' }, { format: 'telegram' }, { events: ['nothing'] }].map(b => api('PATCH', `/api/admin/webhooks/${good.id}`, b).then(() => false, () => true)))
  need(refused.every(Boolean) && (await friend('GET', '/api/admin/webhooks')).status === 403, 'неверный вебхук не сохраняется, зрителю они не видны')
  const probe = async h => (await api('POST', `/api/admin/webhooks/${h.id}/test`)).json
  need((await probe(discord)).ok && (await probe(telegram)).ok && heard('discord')[0].body.embeds[0].description && heard('telegram')[0].path.endsWith('/sendMessage') && heard('telegram')[0].body.chat_id === '42', 'сообщения для Discord и Telegram')
  const away = await probe(moved)
  need(!away.ok && !heard('stolen').length && !away.error.includes(tag), 'переадресация вебхука не выполняется')

  const notes = async (who, lang = 'ru') => (await who('GET', '/api/notifications', undefined, { 'accept-language': lang })).json
  const boss = person('Проверка: загрузчик', 'downloader,approver')
  const wish = sql(`INSERT INTO titles (kind, title, search_names, year) VALUES ('movie', 'Demo Harbor', '{demo harbor}', 2021) RETURNING id;`)
  undo.unshift(() => api('DELETE', `/api/admin/titles/${wish}`))
  const from = Date.now()
  const ask = async () => (await friend('POST', '/api/requests', { titleId: wish, note: 'на вечер' })).json
  const asked = await ask()
  await ask()
  need(Date.now() - from < 1000, 'молчащий вебхук сервер не задерживает')
  const [call] = (await notes(boss)).items
  need((await notes(boss)).unread === 1 && call.kind === 'request' && call.title === 'Demo Harbor' && call.text === 'Проверка: друг просит добавить: на вечер' && !(await notes(friend)).items.length, 'о заявке узнаёт загрузчик, повтор молчит')
  await boss('POST', `/api/requests/${asked.id}/decline`, { reason: 'нет места' })
  need((await notes(friend, 'en')).items[0].text === 'Your request was declined: нет места' && (await notes(boss)).unread === 0, 'отказ — просившему, на его языке; решённая заявка больше не зовёт')
  await ask()
  await boss('POST', `/api/requests/${asked.id}/approve`, { action: 'watch' })
  need((await notes(friend)).items[0].kind === 'approved' && (await notes(boss)).items.length === 2, 'после отказа просьба звучит снова; одобрение — просившему')
  film('Demo Harbor', '6+', 2)
  await friend('PUT', `/api/titles/${orchard}/list`)
  addEpisode(3)
  await scan()
  await until(async () => (await notes(friend)).items.some(n => n.kind === 'available'), 15_000, 'фильм доступен')
  const fresh = async () => (await notes(friend)).items.filter(n => n.kind === 'episode')
  need((await fresh()).length === 1 && (await fresh())[0].text === 'Новая серия: 1 сезон, серия 3' && (await fresh())[0].href === `/title/${orchard}`, 'о новой серии и готовом фильме сказано')
  addEpisode(4)
  await scan()
  await scan()
  need((await fresh()).length === 1 && (await fresh())[0].text === 'Новые серии: 1 сезон, серии 3–4', 'следующая серия дополняет непрочитанное, повторный обход молчит')
  await limit(friend, { maxAge: 6 })
  need(!(await fresh()).length && (await notes(friend)).unread === 3, 'о закрытом тайтле уведомление не видно')
  await limit(friend, { maxAge: null })
  await friend('POST', '/api/notifications/read', { ids: [(await fresh())[0].id] })
  need((await notes(friend)).unread === 3, 'прочитано одно')
  await friend('POST', '/api/notifications/read', {})
  need((await notes(friend)).unread === 0, 'прочитаны все')

  const shelf = join(dirname(series.path), `check-${tag}`)
  const fountain = join(shelf, 'Demo Fountain (2024)')
  mkdirSync(fountain, { recursive: true })
  const known = sql(`INSERT INTO titles (kind, title, search_names, year) VALUES ('series', 'Demo Fountain', '{demo fountain}', 2024) RETURNING id;`)
  await friend('PUT', `/api/titles/${known}/list`)
  for (const n of [1, 2]) writeFileSync(join(fountain, `Demo Fountain - S01E0${n}.mkv`), video(20 + n))
  const extra = (await api('POST', '/api/admin/libraries', { name: `Проверка ${tag}`, kind: 'series', path: shelf })).json
  undo.unshift(async () => { await api('DELETE', `/api/admin/libraries/${extra.id}`); await api('DELETE', `/api/admin/titles/${known}`); rmSync(shelf, { recursive: true, force: true }) })
  await until(async () => (await get('/api/admin/libraries')).find(l => l.id === extra.id).lastScanAt, 20_000, 'новая медиатека просмотрена')
  need((await get(`/api/titles/${known}/episodes`)).every(e => e.available ?? true) && (await fresh()).length === 1, 'первый обход новой медиатеки молчит')
  await sleep(500)
  const count = kind => heard('good', kind).filter(g => [wish, orchard, known].includes(g.body.titleId)).length
  need(count('request') === 2 && count('declined') === 1 && count('approved') === 1 && count('available') === 1 && count('episode') === 2, 'вебхук получил каждое событие по разу')

  const mute = (await api('POST', '/api/admin/indexers', { name: `Проверка ${tag}`, kind: 'torznab', url: 'http://127.0.0.1:1/api' })).json
  undo.unshift(() => api('DELETE', `/api/admin/indexers/${mute.id}`))
  const alarms = async () => (await get('/api/notifications')).items.filter(n => n.kind === 'problem' && n.title === mute.name)
  for (const times of [0, 0, 0, 0, 1, 1]) {
    await api('POST', `/api/admin/indexers/${mute.id}/test`)
    need((await alarms()).length === times, times ? 'замолчал — сказано один раз' : 'один отказ источника — ещё не беда')
  }
  need((await alarms())[0].href === '/admin/sources' && !(await notes(boss)).items.some(n => n.kind === 'problem'), 'о бедах узнаёт только админ')
  await until(async () => heard('broken').length >= 4, 15_000, 'повтор вебхука')
  await sleep(1000)
  const state = (await get('/api/admin/webhooks')).find(h => h.id === broken.id)
  need(heard('broken').length === 4 && state.lastError === 'ответ 500', 'сбойному — ровно один повтор, ошибка видна админу')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(e => { failed = true; console.error('✗ уборка:', e.message) })
rmSync(tmp, { recursive: true })
process.exit(failed ? 1 : 0)
