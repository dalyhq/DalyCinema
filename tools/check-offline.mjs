#!/usr/bin/env node
// Скачивание для просмотра без сети на живом сервере: кому можно, что отдаётся как есть, а что готовится, озвучка и
// качество, продолжение прерванного, уступка тем, кто смотрит, и место, поставленное без сети.
// Нужны ffmpeg, psql и сервер. Интернет не нужен.
//   node tools/check-offline.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { randomBytes, randomUUID } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { env, need, people, seed, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const undo = []
const person = people(base, undo)
const boss = person(`Админ ${tag}`, 'viewer,admin')
const mira = person(`Мира ${tag}`, 'viewer')
const lev = person(`Лев ${tag}`, 'viewer')
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = mira) => ok(await as('GET', path), path)
const send = async (method, path, body, as = mira) => ok(await as(method, path, body), `${method} ${path}`)
const refused = (r, status, code) => {
  if (r.status === status && (!code || r.json?.error?.code === code)) return true
  throw new Error(`ждали отказ ${status} ${code ?? ''}, ответ ${r.status} ${r.text.slice(0, 300)}`)
}
const limit = (who, patch) => send('PATCH', `/api/admin/users/${who.id}`, patch, boss)

// Что умеет приложение на iPhone
const caps = { platform: 'ios', video: ['h264', 'hevc'], audio: ['aac', 'ac3', 'eac3'], containers: ['mp4', 'mov'], hdr: true, maxHeight: 2160, maxChannels: 8, ass: false }
const web = { ...caps, platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxChannels: 2 }

// ─── Файлы ───
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const folder = join(env.DALYCINEMA_MEDIA_ROOTS.split(/[:,]/)[0], `offline-${tag}`)
undo.unshift(async () => { rmSync(folder, { recursive: true, force: true }); rmSync(tmp, { recursive: true, force: true }) })
const ffmpeg = (...a) => execFileSync('ffmpeg', ['-v', 'error', '-y', ...a.map(String)])
const LANGS = ['rus', 'rus', 'eng']
/** `dubs` — подписи дорожек; у каждой свой тон, по нему её и узнаём */
function video(file, { size = '1280x720', secs = 24, dubs = ['Северный', 'Южный', 'Original'], subs = true, codec = 'aac' } = {}) {
  mkdirSync(join(file, '..'), { recursive: true })
  const srt = join(tmp, 's.srt')
  writeFileSync(srt, '1\n00:00:02,000 --> 00:00:05,000\nПервая реплика\n\n2\n00:00:10,000 --> 00:00:12,000\nВторая реплика\n')
  ffmpeg('-f', 'lavfi', '-i', `testsrc2=s=${size}:r=24:d=${secs}`, ...dubs.flatMap((_, i) => ['-f', 'lavfi', '-i', `sine=${300 * (i + 1)}:d=${secs}`]), ...(subs ? ['-i', srt] : []),
    '-map', '0', ...dubs.flatMap((_, i) => ['-map', i + 1]), ...(subs ? ['-map', dubs.length + 1, '-c:s', 'srt', '-metadata:s:s:0', 'language=rus'] : []),
    '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-g', 48, '-c:a', codec,
    ...dubs.flatMap((d, i) => [`-metadata:s:a:${i}`, `title=${d}`, `-metadata:s:a:${i}`, `language=${LANGS[i]}`]), file)
}
const nfo = (kind, name) => `<${kind}><title>${name}</title><plot>Проверка.</plot><year>2021</year></${kind}>`
const film = n => `Demo ${n} ${tag}`
const [LIGHT, MANY, LONG, SHOW] = ['Beacon', 'Harbour', 'Voyage', 'Lantern'].map(film)
for (const [name, ext, more] of [[LIGHT, 'mp4', { dubs: ['Северный'], subs: false }], [MANY, 'mkv', { size: '1920x1080' }], [LONG, 'mkv', { secs: 240, dubs: ['Северный'] }]]) {
  video(join(folder, 'films', `${name} (2021)`, `${name} (2021).${ext}`), more)
  writeFileSync(join(folder, 'films', `${name} (2021)`, 'movie.nfo'), nfo('movie', name))
}
for (const e of [1, 2]) video(join(folder, 'shows', SHOW, `${SHOW} S01E0${e}.mkv`), { secs: 20 + e, dubs: e === 1 ? ['Северный', 'Южный'] : ['Южный', 'Северный'], codec: e === 1 ? 'aac' : 'libopus' })
writeFileSync(join(folder, 'shows', SHOW, 'tvshow.nfo'), nfo('tvshow', SHOW))

// ─── Скачивание, как его делает приложение ───
const raw = (path, as, headers = {}) => fetch(base + path, { headers: { authorization: `Bearer ${as.token}`, ...headers } })
const order = (what, more = {}, as = mira) => send('POST', '/api/offline', { ...what, caps, ...more }, as)
const ready = (id, as = mira) => until(async () => {
  const c = await get(`/api/offline/${id}`, as)
  if (c.state === 'failed') throw new Error('копия не получилась')
  return c.state === 'ready' && c
}, 40_000, 'копия готова')
async function save(id, as = mira) {
  const r = await raw(`/api/offline/${id}/file`, as)
  if (!r.ok) throw new Error(`файл: ${r.status}`)
  const file = join(tmp, `${id}.mp4`)
  writeFileSync(file, Buffer.from(await r.arrayBuffer()))
  return file
}
const probe = file => JSON.parse(execFileSync('ffprobe', ['-v', 'error', '-show_streams', '-show_format', '-of', 'json', file]))
/** Тон звука по числу переходов через ноль */
function tone(file) {
  const pcm = execFileSync('ffmpeg', ['-v', 'error', '-ss', '3', '-t', '4', '-i', file, '-map', '0:a:0', '-ac', '1', '-ar', '48000', '-f', 's16le', '-'], { maxBuffer: 1 << 26 })
  let n = 0
  for (let i = 2; i < pcm.length; i += 2) if (pcm.readInt16LE(i - 2) < 0 !== pcm.readInt16LE(i) < 0) n++
  return Math.round(n / 2 / (pcm.length / 96_000))
}
const near = (a, b, by) => Math.abs(a - b) <= by
const plays = file => { execFileSync('ffmpeg', ['-v', 'error', '-xerror', '-i', file, '-f', 'null', '-']); return true }

let failed = false
try {
  const library = async (name, kind, sub) => {
    const l = await send('POST', '/api/admin/libraries', { name: `${name} ${tag}`, kind, path: join(folder, sub) }, boss)
    undo.unshift(async () => { await boss('DELETE', `/api/admin/libraries/${l.id}`) })
    await send('POST', `/api/admin/libraries/${l.id}/scan`, undefined, boss)
    return l
  }
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE title LIKE :'t';`, { t: `%${tag}` }) })
  await library('Фильмы', 'movies', 'films')
  await library('Сериалы', 'series', 'shows')
  const find = name => until(async () => (await get(`/api/titles?q=${encodeURIComponent(name)}`)).items.find(t => t.title === name && t.available !== false)?.id, 40_000, name)
  const [light, many, long, show] = [await find(LIGHT), await find(MANY), await find(LONG), await find(SHOW)]
  const eps = await until(async () => { const e = await get(`/api/titles/${show}/episodes?season=1`); return e.length === 2 && e }, 20_000, 'серии')
  await until(() => sql(`SELECT count(*) FROM files WHERE title_id = ANY(:'t') AND duration_ms > 0;`, { t: `{${[light, many, long, show]}}` }) === '5', 40_000, 'файлы разобраны')

  // ─── Права ───
  need((await get('/api/me')).offline === true, 'смотрит без ограничений — скачивать можно')
  await limit(lev, { limits: { streams: 1 } })
  need((await get('/api/me', lev)).offline === false && refused(await lev('POST', '/api/offline', { titleId: light, caps }), 403), 'есть ограничения — скачивание закрыто')
  await limit(lev, { limits: { streams: 1, offline: true } })
  need((await get('/api/me', lev)).offline === true, 'администратор открыл')
  need((await fetch(`${base}/api/offline`)).status === 401, 'без входа — 401')
  sql(`UPDATE titles SET age_rating = '18+' WHERE id = :'t';`, { t: light })
  await limit(lev, { maxAge: 12 })
  need(refused(await lev('POST', '/api/offline', { titleId: light, caps }), 404), 'не по возрасту — тайтла нет')
  await limit(lev, { maxAge: null, libraryIds: [] })
  need(refused(await lev('POST', '/api/offline', { titleId: many, caps }), 404), 'медиатека закрыта — тайтла нет')
  await limit(lev, { libraryIds: null })
  sql(`UPDATE titles SET age_rating = NULL WHERE id = :'t';`, { t: light })

  // ─── Как есть ───
  const a = await order({ titleId: light })
  const source = readFileSync(join(folder, 'films', `${LIGHT} (2021)`, `${LIGHT} (2021).mp4`))
  need(a.state === 'ready' && a.sizeBytes === source.length && a.session.decision.video === 'direct', 'играется само — отдаётся исходник, сразу')
  need(readFileSync(await save(a.id)).equals(source), 'файл дошёл целиком')
  need((await order({ titleId: light })).id === a.id, 'повторная просьба — та же копия')
  need(refused(await lev('GET', `/api/offline/${a.id}`), 404) && (await raw(`/api/offline/${a.id}/file`, lev)).status === 404, 'чужая копия не видна')
  need((await fetch(`${base}/api/offline/${a.id}/file`)).status === 401, 'адрес файла без входа не работает')

  // ─── Докачка ───
  const first = await raw(`/api/offline/${a.id}/file`, mira, { range: 'bytes=0-99999' })
  const stamp = first.headers.get('last-modified')
  need(first.status === 206 && first.headers.get('content-range') === `bytes 0-99999/${source.length}` && stamp, 'кусок по Range')
  const rest = await raw(`/api/offline/${a.id}/file`, mira, { 'range': 'bytes=100000-', 'if-range': stamp })
  need(rest.status === 206 && Buffer.concat([Buffer.from(await first.arrayBuffer()), Buffer.from(await rest.arrayBuffer())]).equals(source), 'прерванное продолжается с того же места')
  const tagged = await raw(`/api/offline/${a.id}/file`, mira, { 'range': 'bytes=100000-', 'if-range': first.headers.get('etag') })
  need(tagged.status === 206, 'и по метке файла: так продолжают загрузки Apple')
  await tagged.body.cancel()
  const stale = await raw(`/api/offline/${a.id}/file`, mira, { 'range': 'bytes=100000-', 'if-range': 'Mon, 01 Jan 2001 00:00:00 GMT' })
  need(stale.status === 200, 'файл заменили — отдаётся сначала')
  await stale.body.cancel()

  // ─── Озвучка и качество ───
  const o = await send('POST', '/api/offline/options', { titleId: many, caps })
  need(o.audio.length === 3 && o.audioTrackId === o.audio[0].id, 'варианты: три озвучки, отмечена обычная')
  need(o.qualities.map(q => q.quality).join() === 'original,720,480' && o.qualities[0].sizeBytes > 0, `и качества: ${o.qualities.map(q => `${q.height}p ${(q.sizeBytes / 1e6).toFixed(1)} МБ`).join(', ')}`)
  let b = await order({ titleId: many }, { audioTrackId: o.audio[1].id })
  need(b.session.version.audio.length === 1 && b.session.selection.audioTrackId === o.audio[1].id && b.session.decision.video === 'copy', 'выбранная озвучка — одна, видео не перекодируется')
  b = { ...b, ...await ready(b.id) }
  let file = await save(b.id)
  let p = probe(file)
  need(p.streams.map(s => s.codec_type).sort().join() === 'audio,video' && p.streams.find(s => s.codec_type === 'video').height === 1080, 'в файле одно видео и один звук')
  need(near(tone(file), 600, 15) && near(Number(p.format.duration), 24, 0.2) && plays(file), 'та самая озвучка, нужная длина, играется до конца')
  need(readFileSync(file).length === b.sizeBytes, 'размер назван точно')
  const [text] = b.session.subtitles
  const vtt = await raw(text.vttUrl, mira)
  need(vtt.ok && (await vtt.text()).includes('Вторая реплика'), 'субтитры рядом')
  const small = await order({ titleId: many }, { quality: '720' })
  need(small.id === b.id && small.session.decision.video === 'transcode', 'другое качество заменяет прежнюю копию')
  await ready(small.id)
  file = await save(small.id)
  p = probe(file)
  need(p.streams.find(s => s.codec_type === 'video').height === 720 && near(tone(file), 300, 15) && near(Number(p.format.duration), 24, 0.2) && plays(file), '720p: перекодировано, озвучка обычная, играется')

  // ─── Пределы качества ───
  await limit(lev, { limits: { streams: 1, offline: true, height: 720 } })
  const low = await order({ titleId: many }, {}, lev)
  need(low.state === 'ready' && low.session.decision.video === 'transcode', 'предел 720p действует и здесь, а готовый файл — общий')
  need(probe(await save(low.id, lev)).streams.find(s => s.codec_type === 'video').height === 720, 'выше предела не отдаётся')
  await limit(lev, { limits: { height: null, transcode: false } })
  need(refused(await lev('POST', '/api/offline', { titleId: many, caps, quality: '480' }), 409, 'transcode_off'), 'перекодирование закрыто — честный отказ')
  need((await send('POST', '/api/offline/options', { titleId: many, caps }, lev)).qualities.map(q => q.quality).join() === 'original', 'и в вариантах только оригинал')
  await limit(lev, { limits: { offline: false } })
  need((await raw(`/api/offline/${low.id}/file`, lev)).status === 403, 'право забрали — файл не отдаётся')

  // ─── Сезон ───
  const dub = (await send('POST', '/api/offline/options', { titleId: show, episodeId: eps[0].id, caps })).audio.find(x => x.title === 'Южный')
  const pair = []
  for (const e of eps) pair.push(await order({ titleId: show, episodeId: e.id }, { audioTrackId: dub.id }))
  need(pair[0].session.next?.id === eps[1].id && pair[0].session.episode.id === eps[0].id && !pair[1].session.next, 'серия знает следующую')
  for (const [i, x] of pair.entries()) {
    await ready(x.id)
    const f = await save(x.id)
    // У второй серии «Южный» — первая дорожка
    if (!near(tone(f), i ? 300 : 600, 15) || !plays(f)) throw new Error(`серия ${i + 1}: не та озвучка, тон ${tone(f)}`)
  }
  need(true, 'сезон — в одной озвучке, хотя дорожки стоят в разном порядке')
  need(probe(join(tmp, `${pair[1].id}.mp4`)).streams.find(s => s.codec_type === 'audio').codec_name === 'aac', 'Opus стал AAC: его понимает плеер Apple')

  // ─── Недокачанное ───
  const clip = join(tmp, 'clip.mkv')
  video(clip, { secs: 30, size: '1920x1080', subs: false })
  const lab = await seed(`Quiet.Tide.${tag}.2020.1080p.WEB-DL.mkv`, [{ path: 'x', data: readFileSync(clip) }], { bps: 300_000 })
  undo.unshift(async () => lab.close())
  const down = await send('POST', '/api/downloads', { source: lab.torrent().toString('base64'), keep: false }, boss)
  undo.unshift(async () => { await boss('DELETE', `/api/downloads/${down.id}?files=true`) })
  const tide = down.titleId ?? await until(async () => sql(`SELECT coalesce(title_id::text, '') FROM downloads WHERE id = :'d';`, { d: down.id }), 20_000, 'тайтл раздачи')
  await until(() => sql(`SELECT count(*) FROM files WHERE title_id = :'t';`, { t: tide }) !== '0', 30_000, 'файл раздачи')
  need(refused(await mira('POST', '/api/offline', { titleId: tide, caps }), 409, 'offline_torrent'), 'ещё качается на сервер — сказано прямо')

  // ─── Просмотр важнее ───
  const usual = (await get('/api/admin/settings', boss)).playback
  undo.unshift(() => send('PATCH', '/api/admin/settings', { playback: { preset: usual.preset, threads: usual.threads } }, boss))
  await send('PATCH', '/api/admin/settings', { playback: { preset: 'slower', threads: 1 } }, boss)
  const heavy = await order({ titleId: long }, { quality: '480' })
  const progress = async () => (await get(`/api/offline/${heavy.id}`)).progress ?? 0
  await until(async () => await progress() > 0, 20_000, 'копия готовится')
  const t0 = Date.now()
  const s = await send('POST', '/api/playback', { titleId: many, caps: web, quality: '480' }, boss)
  const master = await (await fetch(base + s.url)).text()
  const list = new URL(master.split('\n').find(l => l.trim() && !l.startsWith('#')), base + s.url)
  const media = await (await fetch(list)).text()
  const part = await fetch(new URL(media.split('\n').find(l => l.trim() && !l.startsWith('#')), list))
  await part.arrayBuffer()
  const wait = Date.now() - t0
  need(part.ok && wait < 8000, `зритель с перекодированием начал через ${wait} мс, хотя копия готовилась`)
  await sleep(2500)
  const held = await progress()
  await sleep(4000)
  need(await progress() === held && held < 1, `пока он смотрит, копия стоит: ${Math.round(held * 100)} %`)
  const playing = (await get('/api/admin/overview', boss)).playing
  need(playing.length === 1 && !JSON.stringify(playing).includes(mira.id), 'скачивающий не числится среди тех, кто смотрит')
  const speed = async headers => { const t = Date.now(); const x = await (await raw(`/api/offline/${a.id}/file`, mira, headers)).arrayBuffer(); return x.byteLength / 1000 / (Date.now() - t) }
  const [home, away] = [await speed({}), await speed({ 'x-forwarded-for': '203.0.113.7' })]
  need(home > 20 && away < 3.5, `наружу копия уступает ему канал: ${away.toFixed(1)} МБ/с, дома — ${home.toFixed(0)}`)
  await send('DELETE', `/api/playback/${s.id}`, undefined, boss)
  await until(async () => await progress() > held, 15_000, 'копия пошла дальше')
  need(true, 'зритель ушёл — пошла дальше')
  need(JSON.stringify(await get('/api/admin/jobs', boss)).includes(`Копия для устройства: ${LONG}`), 'администратор видит её среди задач')
  await send('DELETE', `/api/offline/${heavy.id}`)
  await until(() => sql(`SELECT count(*) FROM jobs WHERE kind = 'offline';`) === '0', 15_000, 'отменённая копия остановилась')
  need((await get('/api/offline')).every(c => c.id !== heavy.id), 'отмена останавливает подготовку')
  need(sql(`SELECT count(*) FROM watch_log WHERE user_id = :'u';`, { u: mira.id }) === '0' && sql(`SELECT count(*) FROM watch_state WHERE user_id = :'u';`, { u: mira.id }) === '0', 'в историю просмотров скачивание не попало')

  // ─── Место без сети ───
  const place = (positionMs, agoMs, more = {}) => ({ positionMs, durationMs: 240_000, agoMs, versionId: long, logId: randomUUID(), watchedMs: 0, platform: 'ios', ...more })
  const sync = async (what, p) => (await send('POST', '/api/offline/sync', { items: [{ ...what, place: p }] }))[0]
  let r = await sync({ titleId: long }, place(90_000, 60_000))
  need(r.positionMs === 90_000 && near(r.agoMs, 60_000, 3000), 'место без сети принято, со своим временем')
  r = await sync({ titleId: long }, place(30_000, 3600_000))
  need(r.positionMs === 90_000, 'место часовой давности свежее не затёрло')
  r = await sync({ titleId: long }, place(120_000, 0))
  need(r.positionMs === 120_000, 'а более свежее — заменило')
  r = await sync({ titleId: long })
  need(r.positionMs === 120_000 && r.watched === false, 'просто спросить тоже можно')
  const log = place(238_000, 0, { watchedMs: 118_000 })
  for (let i = 0; i < 2; i++) r = await sync({ titleId: long }, log)
  need(r.watched && r.positionMs === 0 && sql(`SELECT count(*) || ' ' || max(watched_ms) || ' ' || bool_and(completed) FROM watch_log WHERE user_id = :'u';`, { u: mira.id }) === '1 118000 true', 'досмотрел без сети: просмотрено, в истории один раз, хотя отправлено дважды')
  need(sql(`SELECT plays FROM watch_state WHERE user_id = :'u' AND title_id = :'t';`, { u: mira.id, t: long }) === '1', 'и просмотр посчитан один')
  await limit(mira, { libraryIds: [] })
  r = (await send('POST', '/api/offline/sync', { items: [{ titleId: long }, { titleId: randomUUID() }] }))
  need(r[0].closed === true && r[1].closed === false, 'доступ закрыли — приложение узнает; пропавший с сервера тайтл оставит себе')
  await limit(mira, { libraryIds: null })

  // ─── Уборка ───
  const files = () => sql(`SELECT count(*) FROM offline o JOIN sessions s ON s.id = o.session_id WHERE s.user_id = :'u';`, { u: mira.id })
  for (const c of await get('/api/offline')) await send('DELETE', `/api/offline/${c.id}`)
  need(files() === '0', 'забрал — на сервере копий не осталось')
}
catch (e) { failed = true; console.error('✗', e.message) }
finally { for (const f of undo) await f().catch(e => console.error('уборка:', e.message)) }
process.exit(failed ? 1 : 0)
