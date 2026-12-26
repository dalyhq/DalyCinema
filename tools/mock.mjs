#!/usr/bin/env bun
// Сервер-мок для приложений: по сети отдаёт то же, что сайт показывает с `?mock=1` (apps/web/app/api/mock).
//
//   bun tools/mock.mjs [--port 4650] [--flag role=viewer --flag old=1 …] [--no-video] [--verbose]
//
// Слушает 127.0.0.1; эмулятор Android видит его как http://10.0.2.2:4650. Состояние живёт в памяти.
// Вход: любой Bearer-токен, кроме «dead» (он — 401) и отозванных через logout; «mock» не отзывается никогда.
//   local — любое имя, пароль «key»; demo; вход по коду — сам подтвердится на третий вопрос или по verifyUrl.
// Флаги сценариев — те же, что у сайта: шапка mock/index.ts и соседей. Свои у инструмента:
//   play=direct|hls — чем играть (иначе h264 — файлом, hevc — HLS), device=wait|expired — вход по коду (wait — и у плагинов),
//   ways=demo|local|both|none — чем входят; здесь по умолчанию both.
// Управление на ходу, без входа; смена флагов начинает мок с чистого листа и рвёт сокеты:
//   GET /mock/flags · POST /mock/flags {"role":"viewer","old":null} или ?role=viewer · DELETE /mock/flags — как при запуске
//   POST /mock/live {"type":"command","command":{"type":"pause"},"from":"Телефон"} — команда с пульта в /api/me/live
//   POST /mock/changes {"type":"access","code":"session_closed","message":""} — всем приложениям в /api/me/changes
// Картинки — Lorem Picsum с кэшем на диске, без сети рисует ffmpeg; SVG превращает в PNG `sips` (macOS).
// Ролик на 24 минуты, четыре озвучки, спрайты и HLS собирает ffmpeg при первом запуске в $TMPDIR/dalycinema-mock.
// Чего нет: место просмотра не запоминается, изменяющие запросы, которых мок сайта не знает, отвечают 204.
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

const { values: args } = parseArgs({ options: { 'port': { type: 'string', default: '4650' }, 'flag': { type: 'string', multiple: true, default: [] }, 'no-video': { type: 'boolean' }, 'verbose': { type: 'boolean' } } })
const WEB = resolve(import.meta.dir, '../apps/web')
const TMP = join(tmpdir(), 'dalycinema-mock')
const PICS = join(TMP, 'images')
// Поменялось содержимое ролика — меняем и имя папки
const FILM = join(TMP, 'film-1')
mkdirSync(PICS, { recursive: true })

class Fail extends Error { constructor(status, code, message, more) { super(message); Object.assign(this, { status, code, more }) } }
const missing = () => { throw new Fail(404, 'not_found', 'не найдено') }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const hash = s => createHash('sha256').update(s).digest('hex').slice(0, 16)
async function run(...cmd) {
  const p = Bun.spawn(cmd, { stdout: 'ignore', stderr: 'pipe' })
  const said = await new Response(p.stderr).text()
  if (await p.exited) throw new Error(`${cmd[0]}: ${said.trim().split('\n').slice(-3).join(' ')}`)
}
const ffmpeg = (...a) => run('ffmpeg', '-hide_banner', '-loglevel', 'error', '-nostdin', '-y', ...a)
/** Одна работа на ключ: параллельные запросы ждут её же, неудача не запоминается */
const jobs = new Map()
function once(key, work) {
  if (!jobs.has(key)) jobs.set(key, work().catch((e) => { jobs.delete(key); throw e }))
  return jobs.get(key)
}
/** Файл появляется целиком или никак: прерванная сборка не должна остаться в кэше */
const made = (path, make) => once(path, async () => {
  if (existsSync(path)) return path
  const draft = path.replace(/(\.\w+)?$/, `.${process.pid}$1`)
  try { await make(draft); renameSync(draft, path) }
  finally { rmSync(draft, { recursive: true, force: true }) }
  return path
})

// ─── Мок сайта ───

// Адрес сайта в ответах: подменяется тем, по которому пришёл запрос
const ORIGIN = 'http://site.mock'
const blobs = new Map()
globalThis.window = globalThis
URL.createObjectURL = (b) => { const name = `b${blobs.size}`; blobs.set(name, b); return `/api/images/${name}` }

/** То, что для сайта делает Nuxt: путь `~/` и функции из utils без импорта */
const nuxt = {
  name: 'nuxt',
  setup(b) {
    const utils = [...new Bun.Glob('*.ts').scanSync(join(WEB, 'app/utils'))].flatMap(f => [...readFileSync(join(WEB, 'app/utils', f), 'utf8').matchAll(/^export (?:async )?(?:const|function) (\w+)/gm)].map(m => [m[1], f]))
    b.onResolve({ filter: /^~\// }, a => ({ path: Bun.resolveSync(`./${a.path.slice(2)}`, join(WEB, 'app')) }))
    b.onLoad({ filter: /\/api\/mock\/\w+\.ts$/ }, (a) => {
      const code = readFileSync(a.path, 'utf8')
      const need = utils.filter(([n]) => new RegExp(`(?<![\\w.'])${n}\\(`).test(code) && !new RegExp(`(?:const|function|let) ${n}\\b|import .*\\b${n}\\b`).test(code))
      return { contents: need.map(([n, f]) => `import { ${n} } from '~/utils/${f.slice(0, -3)}';`).join('') + code, loader: 'ts' }
    })
  },
}
const first = () => new URLSearchParams([['ways', 'both'], ...args.flag.map(f => f.split(/=(.*)/s).slice(0, 2)).map(([k, v]) => [k, v ?? '1'])].reduce((m, [k, v]) => m.set(k, v), new Map()))
let flags = first()
let mock
let round = 0
/** Флаги мок читает один раз, при загрузке: новые флаги — новая копия модуля. Заодно подхватываются правки файлов */
async function load() {
  globalThis.location = { search: `?mock=1&${flags}`, origin: ORIGIN, pathname: '/' }
  const built = await Bun.build({ entrypoints: [join(WEB, 'app/api/mock/index.ts')], target: 'bun', plugins: [nuxt], define: { 'import.meta.dev': 'true' } })
  const file = join(TMP, `mock-${process.pid}-${++round}.mjs`)
  await Bun.write(file, built.outputs[0])
  try { mock = await import(file) }
  finally { rmSync(file, { force: true }) }
  for (const ws of sockets) ws.close(1001)
}

/** Настоящий сервер шлёт их целыми, а сайту всё равно: доли миллисекунд уронили бы разбор в приложении */
const WHOLE = /(?:^m|M)s$|Bytes$|Bps$/
/** Ответ мока → ответ сервера: картинки и вложенные файлы получают свои адреса */
function local(v, origin) {
  if (typeof v === 'string') {
    const pic = /^https:\/\/picsum\.photos\/id\/(\d+)\/(\d+)\/(\d+)$/.exec(v)
    if (pic) return `/api/images/p${pic[1]}-${pic[2]}x${pic[3]}`
    if (v.startsWith('data:')) {
      const name = `f${hash(v)}`
      if (!blobs.has(name)) blobs.set(name, inline(v))
      return `/api/images/${name}`
    }
    return v === '/_mock/trailer.mp4' ? '/api/trailers/x1' : v.replaceAll(ORIGIN, origin)
  }
  if (Array.isArray(v)) return v.map(x => local(x, origin))
  return v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, typeof x === 'number' && WHOLE.test(k) ? Math.round(x) : local(x, origin)])) : v
}
function inline(url) {
  const [, type, base64, data] = /^data:([^,]*?)(;base64)?,(.*)$/s.exec(url)
  return new Blob([base64 ? Buffer.from(data, 'base64') : decodeURIComponent(data)], { type })
}

// ─── Картинки ───

const NOTHING = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
let offlineUntil = 0
const photo = (id, w, h) => made(join(PICS, `${id}-${w}x${h}.jpg`), async (draft) => {
  if (Date.now() < offlineUntil) throw new Error('без сети')
  const r = await fetch(`https://picsum.photos/id/${id}/${w}/${h}`, { signal: AbortSignal.timeout(8000) }).catch((e) => { offlineUntil = Date.now() + 60_000; throw e })
  if (!r.ok) throw new Error(`picsum: ${r.status}`)
  await Bun.write(draft, await r.arrayBuffer())
})
/** Рисунок вместо фотографии: один и тот же номер — одни и те же цвета */
const drawn = (id, w, h) => made(join(PICS, `${id}-${w}x${h}.drawn.jpg`), (draft) => {
  const c = hash(`${id}`)
  return ffmpeg('-f', 'lavfi', '-i', `gradients=s=${w}x${h}:c0=0x${c.slice(0, 6)}:c1=0x${c.slice(6, 12)}:nb_colors=2:x0=0:y0=0:x1=${w}:y1=${h}:d=1`, '-frames:v', '1', '-q:v', '4', draft)
})
const picture = (id, w, h) => photo(id, w, h).catch(() => drawn(id, w, h))
/** Android не показывает SVG, а настоящий сервер рисует их сам */
const raster = (name, svg) => made(join(PICS, `${name}.png`), async (draft) => {
  const [w, h] = /viewBox="0 0 ([\d.]+) ([\d.]+)"/.exec(svg)?.slice(1).map(Number) ?? [64, 64]
  const k = 512 / Math.max(w, h)
  await Bun.write(`${draft}.svg`, svg.replace(/<svg[^>]*>/, t => t.replace(/ (width|height)="[^"]*"/g, '').replace('<svg', `<svg width="${w * k}" height="${h * k}"`)))
  try { await run('sips', '-s', 'format', 'png', `${draft}.svg`, '--out', draft) }
  finally { rmSync(`${draft}.svg`, { force: true }) }
})
const KEEP = { 'cache-control': 'public, max-age=3600' }
async function image(name) {
  const pic = /^p(\d+)-(\d+)x(\d+)$/.exec(name)
  if (pic) {
    const path = await picture(...pic.slice(1).map(Number)).catch(() => null)
    return path ? new Response(Bun.file(path), { headers: KEEP }) : new Response(NOTHING, { headers: { 'content-type': 'image/png' } })
  }
  const b = blobs.get(name) ?? missing()
  if (!b.type.startsWith('image/svg')) return new Response(b, { headers: { 'content-type': b.type || 'application/octet-stream', ...KEEP } })
  const path = await raster(name, await b.text()).catch(() => null)
  return new Response(path ? Bun.file(path) : NOTHING, { headers: { 'content-type': 'image/png', ...KEEP } })
}

// ─── Видео ───

const LENGTH = 1450
/** Озвучки мока: у каждой свой тон, чтобы смену было слышно */
const TONES = { a1: [220, 'rus'], a2: [330, 'rus'], a3: [392, 'rus'], a4: [523, 'jpn'] }
const VOICES = Object.keys(TONES)
const film = () => made(FILM, async (dir) => {
  console.log('Собираем ролик, около минуты…')
  mkdirSync(dir)
  const at = f => join(dir, f)
  const shots = await Promise.all([1022, 117, 242, 1064].map(id => picture(id, 1920, 1080)))
  const pan = shots.map((_, n) => `[${n}:v]scale=2400:-2,crop=1280:720:x='(iw-1280)*t/45':y='(ih-720)/2',setsar=1,format=yuv420p[v${n}];`).join('')
  await ffmpeg(...shots.flatMap(s => ['-loop', '1', '-framerate', '24', '-t', '45', '-i', s]), '-filter_complex', `${pan}[v0][v1][v2][v3]concat=n=4:v=1[v]`, '-map', '[v]',
    '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '27', '-g', '48', '-keyint_min', '48', '-sc_threshold', '0', at('piece.mp4'))
  await ffmpeg('-stream_loop', '-1', '-i', at('piece.mp4'), ...VOICES.flatMap(a => ['-f', 'lavfi', '-i', `aevalsrc='0.08*sin(2*PI*${TONES[a][0]}*t)*lt(mod(t,2),0.4)':s=48000:c=stereo`]),
    '-map', '0:v', ...VOICES.flatMap((_, i) => ['-map', `${i + 1}:a`]), '-c:v', 'copy', '-c:a', 'aac', '-b:a', '64k', '-t', `${LENGTH}`, ...VOICES.flatMap((a, i) => [`-metadata:s:a:${i}`, `language=${TONES[a][1]}`]), '-movflags', '+faststart', at('full.mp4'))
  const parts = (map, name) => { mkdirSync(at(name)); return ['-map', map, '-c', 'copy', '-t', `${LENGTH}`, '-f', 'hls', '-hls_time', '6', '-hls_playlist_type', 'vod', '-hls_segment_type', 'fmp4', '-hls_fmp4_init_filename', 'init.mp4', '-hls_segment_filename', at(`${name}/%d.m4s`), at(`${name}/index.m3u8`)] }
  await ffmpeg('-i', at('full.mp4'), ...parts('0:v', 'v'), ...VOICES.flatMap((a, i) => parts(`0:a:${i}`, a)), '-map', '0:v', '-map', '0:a:0', '-c', 'copy', '-t', '92', '-movflags', '+faststart', at('trailer.mp4'))
  // Только ключевые кадры: разбирать весь ролик ради превью незачем
  await ffmpeg('-skip_frame', 'nokey', '-i', at('full.mp4'), '-vf', 'fps=1/10,scale=240:136,tile=10x10', '-start_number', '0', at('%d.jpg'))
  rmSync(at('piece.mp4'))
  console.log('Ролик готов')
})
/** Файл ровно с этими озвучками: приложение сопоставляет дорожки по порядку */
const cut = voices => film().then(() => made(join(FILM, `tracks-${voices.join('-')}.mp4`), draft =>
  ffmpeg('-i', join(FILM, 'full.mp4'), '-map', '0:v', ...voices.flatMap(a => ['-map', `0:a:${VOICES.indexOf(a)}`]), '-c', 'copy', '-movflags', '+faststart', draft)))
const voice = a => (VOICES.includes(a) ? a : 'a1')

function ranged(req, path, type) {
  const f = Bun.file(path)
  if (!f.size) missing()
  const headers = { 'content-type': type, 'accept-ranges': 'bytes', 'cache-control': 'private, max-age=0', 'etag': `"${f.size}"` }
  const m = /^bytes=(\d*)-(\d*)$/.exec(req.headers.get('range') ?? '')
  const same = [null, headers.etag].includes(req.headers.get('if-range'))
  if (!m || !same || (!m[1] && !m[2])) return new Response(f, { headers })
  const from = m[1] ? Number(m[1]) : Math.max(0, f.size - Number(m[2]))
  const to = m[1] && m[2] ? Math.min(Number(m[2]), f.size - 1) : f.size - 1
  if (from > to) return new Response(null, { status: 416, headers: { ...headers, 'content-range': `bytes */${f.size}` } })
  return new Response(f.slice(from, to + 1), { status: 206, headers: { ...headers, 'content-range': `bytes ${from}-${to}/${f.size}` } })
}

/** Сеанс или копия: какие озвучки внутри и тексты субтитров */
const plays = new Map()
async function dress(s, base, mode) {
  const voices = s.version.audio.map(a => a.id)
  const audio = voices.includes(s.selection.audioTrackId) ? s.selection.audioTrackId : voices[0]
  const text = async url => (!url ? null : (url.startsWith('data:') ? inline(url) : blobs.get(url.split('/').pop()))?.text())
  const subs = new Map(await Promise.all(s.subtitles.flatMap(t => [[`${t.id}.vtt`, t.vttUrl], [`${t.id}.ass`, t.assUrl]]).map(async ([k, url]) => [k, await text(url)])))
  plays.set(base, { voices, audio, langs: s.version.audio.map(a => a.lang), subs, partMs: s.subtitles[0]?.partMs })
  return {
    ...s, mode, url: mode === 'direct' ? `${base}/file` : `${base}/hls/master.m3u8`, selection: { ...s.selection, audioTrackId: audio, subtitleTrackId: s.subtitles.find(t => t.id === s.selection.subtitleTrackId)?.id ?? null },
    decision: mode === 'direct' ? { video: 'direct', audio: 'direct', reason: null } : { video: 'copy', audio: 'transcode', reason: 'Устройство не умеет E-AC-3' },
    subtitles: s.subtitles.map(t => ({ ...t, vttUrl: t.vttUrl && `${base}/subs/${t.id}.vtt`, assUrl: t.assUrl && `${base}/subs/${t.id}.ass` })),
    storyboard: s.storyboard && { ...s.storyboard, url: `${base}/board/{n}.jpg` },
  }
}
const ms = t => t.split(':').reduce((a, x) => a * 60 + Number(x), 0) * 1000
/** Кусок субтитров, как у раздачи: с захватом прошлого на стыке */
function part(vtt, n, partMs) {
  const [head, ...cues] = vtt.split('\n\n')
  return [head, ...cues.filter((c) => { const m = /^([\d:.]+) --> ([\d:.]+)/.exec(c); return m && ms(m[1]) < (n + 1) * partMs && ms(m[2]) > n * partMs - 10_000 })].join('\n\n')
}
const PLAYLIST = 'application/vnd.apple.mpegurl'
async function media(req, base, rest, q) {
  const s = plays.get(base) ?? missing()
  if (rest === 'file') return ranged(req, await cut(s.voices.map(voice)), 'video/mp4')
  if (rest === 'hls/master.m3u8') {
    await film()
    const list = s.voices.map((a, i) => `#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="${a}",${s.langs[i] ? `LANGUAGE="${s.langs[i]}",` : ''}DEFAULT=${a === s.audio ? 'YES' : 'NO'},AUTOSELECT=YES,CHANNELS="2",URI="${a}/index.m3u8"`)
    return new Response(['#EXTM3U', '#EXT-X-VERSION:7', '#EXT-X-INDEPENDENT-SEGMENTS', ...list, '#EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1280x720,CODECS="avc1.64001f,mp4a.40.2",VIDEO-RANGE=SDR,CLOSED-CAPTIONS=NONE,FRAME-RATE=24.000,AUDIO="a"', 'v/index.m3u8', ''].join('\n'), { headers: { 'content-type': PLAYLIST } })
  }
  const hls = /^hls\/(\w+)\/(index\.m3u8|init\.mp4|\d+\.m4s)$/.exec(rest)
  if (hls) {
    if (hls[1] !== 'v' && !s.voices.includes(hls[1])) missing()
    return ranged(req, join(await film(), hls[1] === 'v' ? 'v' : voice(hls[1]), hls[2]), hls[2].endsWith('m3u8') ? PLAYLIST : hls[1] === 'v' ? 'video/mp4' : 'audio/mp4')
  }
  const board = /^board\/(\d+)\.jpg$/.exec(rest)
  if (board) return ranged(req, join(await film(), `${board[1]}.jpg`), 'image/jpeg')
  const text = s.subs.get(rest.replace(/^subs\//, '')) ?? missing()
  const vtt = rest.endsWith('.vtt')
  return new Response(vtt && s.partMs ? part(text, Number(q.get('part') ?? 0), s.partMs) : text, { headers: { 'content-type': vtt ? 'text/vtt; charset=utf-8' : 'text/x-ssa; charset=utf-8' } })
}

// ─── То, чего мок сайта не знает ───

const dead = new Set(['dead'])
const codes = new Map()
let tokens = 0
const enter = () => ({ token: `mock-${Date.now()}-${++tokens}` })
const copies = new Map()
/** Копия готовится несколько секунд, как настоящая */
function copy(c) {
  const t = (Date.now() - c.from) / 4000
  return { id: c.id, titleId: c.titleId, episodeId: c.episodeId, state: t >= 1 ? 'ready' : t < 0.25 ? 'queued' : 'preparing', progress: t >= 1 ? 1 : t < 0.25 ? null : t, sizeBytes: c.bytes }
}
const ask = (method, path, body, q = new URLSearchParams()) => mock.handle(method, path, q, body)
const orderOf = b => ({ titleId: b.titleId, episodeId: b.episodeId ?? undefined })

const own = [
  ['POST', /^\/auth\/local$/, (_, b) => { if (!b.login?.trim() || b.password !== 'key') throw new Fail(401, 'wrong_login', 'имя или пароль не подошли'); return enter() }],
  ['POST', /^\/auth\/demo$/, enter],
  ['POST', /^\/auth\/logout$/, (_, __, token) => { if (token && token !== 'mock') dead.add(token) }],
  ['POST', /^\/auth\/device\/start$/, () => { const code = crypto.randomUUID(); codes.set(code, 0); return { deviceCode: code, userCode: 'K7QM-24', verifyUrl: `${ORIGIN}/link?code=K7QM-24`, intervalMs: 2000, expiresInMs: 600_000 } }],
  ['POST', /^\/auth\/device\/poll$/, (_, b) => {
    if (!codes.has(b.deviceCode) || flags.get('device') === 'expired') missing()
    const asked = codes.get(b.deviceCode) + 1
    codes.set(b.deviceCode, asked)
    if (asked < 3 || (flags.get('device') === 'wait' && asked < 1e6)) return { status: 'pending' }
    codes.delete(b.deviceCode)
    return { status: 'ok', ...enter() }
  }],
  // Вход плагина с телевизора: сайт ждёт код с экрана и подтверждает на третий вопрос
  ['POST', /^\/me\/plugins\/(\w+)\/oauth$/, async (m, b) => {
    if (!b.device) return ask('POST', `/me/plugins/${m[1]}/oauth`, b)
    codes.set('экран', 0)
    return { state: 'экран', userCode: 'QX47-PD', url: 'https://films.example.org/device', urlComplete: 'https://films.example.org/device?code=QX47-PD', intervalMs: 2000 }
  }],
  ['POST', /^\/me\/plugins\/(\w+)\/oauth\/finish$/, (m, b) => {
    const asked = (codes.get(b.state) ?? 3) + 1
    codes.set(b.state, asked)
    return asked < 3 || flags.get('device') === 'wait' ? { done: false } : ask('POST', `/me/plugins/${m[1]}/oauth/finish`, b)
  }],
  ['GET', /^\/health$/, () => ({ ok: true, version: '0.1.0' })],
  ['GET', /^\/me$/, async () => ({ ...await ask('GET', '/me'), ...(!flags.has('old') && { offline: true }) })],
  // Настройки общие для всех устройств: части сливаются, и о перемене узнают все
  ['PATCH', /^\/me\/settings$/, async (_, b) => {
    const part = v => v && typeof v === 'object' && !Array.isArray(v)
    const now = (await ask('GET', '/me')).settings
    const settings = await ask('PATCH', '/me/settings', Object.fromEntries(Object.entries(b).map(([k, v]) => [k, part(v) ? { ...now[k], ...v } : v])))
    tell({ type: 'settings', settings })
    return settings
  }],
  ['PUT', /^\/titles\/([^/]+)\/prefs$/, async (m, b) => {
    const prefs = await ask('PUT', `/titles/${m[1]}/prefs`, b)
    tell({ type: 'title', titleId: m[1] })
    return prefs
  }],
  ['POST', /^\/playback$/, async (_, b) => {
    const s = await ask('POST', '/playback', b)
    return dress(s, `/api/playback/${s.id}`, flags.get('play') ?? (s.version.codec === 'h264' && s.quality === 'original' ? 'direct' : 'hls'))
  }],
  ['*', /^\/offline(\/.*)?$/, () => { if (flags.has('old')) missing(); return own }],
  ['POST', /^\/offline\/options$/, async (_, b) => {
    const s = await ask('POST', '/playback', orderOf(b))
    return { audio: s.version.audio, audioTrackId: s.selection.audioTrackId, durationMs: s.durationMs, qualities: [['original', 1080, 1.46e9], ['720', 720, 6.1e8], ['480', 480, 2.9e8]].map(([quality, height, sizeBytes]) => ({ quality, height, sizeBytes })) }
  }],
  ['POST', /^\/offline\/sync$/, (_, b) => b.items.map(({ titleId, episodeId = null, place: p }) => ({ titleId, episodeId, closed: false, ...(p && { positionMs: p.positionMs, watched: p.watched, agoMs: p.agoMs }) }))],
  ['POST', /^\/offline$/, async (_, b) => {
    const s = await ask('POST', '/playback', orderOf(b))
    if (s.streaming) throw new Fail(409, 'offline_torrent', 'на сервере видео ещё нет целиком')
    const id = `copy-${b.episodeId ?? b.titleId}`
    const audio = s.version.audio.find(a => a.id === b.audioTrackId) ?? s.version.audio.find(a => a.id === s.selection.audioTrackId) ?? s.version.audio[0]
    const quality = b.quality ?? 'original'
    const version = { ...s.version, audio: [audio] }
    const c = { id, titleId: b.titleId, episodeId: b.episodeId ?? null, from: Date.now(), bytes: Bun.file(await cut([voice(audio.id)])).size }
    copies.set(id, c)
    const session = await dress({ ...s, id, version, versions: [version], quality, qualities: [quality], selection: { ...s.selection, audioTrackId: audio.id }, streaming: false }, `/api/offline/${id}`, 'direct')
    return { ...copy(c), session }
  }],
  ['GET', /^\/offline$/, () => [...copies.values()].map(copy)],
  ['GET', /^\/offline\/([^/]+)$/, m => copy(copies.get(m[1]) ?? missing())],
  ['DELETE', /^\/offline\/([^/]+)$/, (m) => { copies.delete(m[1]) }],
]

// ─── Сеть ───

const json = (v, status = 200) => (v === undefined ? new Response(null, { status: 204 }) : Response.json(v, { status }))
function failure(e) {
  if (!e?.status || !e.code) console.error(e)
  const { status = 500, code = 'internal', message, field, more } = e?.status && e.code ? e : { message: 'внутренняя ошибка сервера' }
  return json({ error: { code, message: message || (code === 'unauthorized' ? 'нужно войти' : code), ...(field && { field }), ...more } }, status)
}

/** Живой ответ. Отказ до первого события — обычная ошибка с кодом, как у сервера */
async function live(path, q, origin) {
  const stop = new AbortController()
  const begun = Promise.withResolvers()
  let out, alive
  const say = (s) => { if (!stop.signal.aborted) out.enqueue(s) }
  const end = () => { clearInterval(alive); if (!stop.signal.aborted) { stop.abort(); out.close() } }
  const body = new ReadableStream({ start: (c) => { out = c }, cancel: () => { clearInterval(alive); stop.abort() } })
  alive = setInterval(say, 5000, ':\n\n')
  mock.stream(path, q, stop.signal, (e) => { say(`event: ${e.event}\ndata: ${JSON.stringify(local(e.data, origin))}\n\n`); begun.resolve() }).then(() => { begun.resolve(); end() }, (e) => { begun.reject(e); end() })
  await begun.promise
  return new Response(body.pipeThrough(new TextEncoderStream()), { headers: { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' } })
}

const sockets = new Set()
/** Приложения, которые слушают /api/me/changes */
const listeners = new Set()
const tell = m => listeners.forEach(ws => ws.send(JSON.stringify(m)))
const LIVE = /^\/(?:discover|releases|titles\/[^/]+\/releases)\/(?:live|look)$/
/** Без входа: сам вход, картинки и видео, где ключ — номер сеанса */
const OPEN = /^\/(?:auth\/|health$|apps(?:\/|$)|images\/|invites\/|trailers\/|playback\/[^/]+\/(?:file|hls|subs|board)(?:\/|$))/

async function control(req, url) {
  if (url.pathname === '/mock/live' && req.method === 'POST') {
    if (!globalThis.__live) throw new Fail(409, 'not_connected', 'к /api/me/live никто не подключён')
    globalThis.__live(await req.json())
    return json()
  }
  if (url.pathname === '/mock/changes' && req.method === 'POST') { tell(await req.json()); return json({ heard: listeners.size }) }
  if (url.pathname !== '/mock/flags') missing()
  if (req.method === 'DELETE') flags = first()
  if (req.method === 'POST') {
    const text = await req.text()
    for (const [k, v] of [...url.searchParams, ...Object.entries(text ? JSON.parse(text) : {})]) v == null || v === false ? flags.delete(k) : flags.set(k, v === true ? '1' : `${v}`)
  }
  if (req.method !== 'GET') await load()
  return json(Object.fromEntries(flags))
}

async function answer(req, server, url) {
  const { pathname, searchParams: q } = url
  if (pathname.startsWith('/mock/')) return control(req, url)
  if (/^\/stickers\/\w+\.png$/.test(pathname)) return new Response(Bun.file(join(WEB, 'public', pathname)), { headers: KEEP })
  if (pathname === '/link') {
    for (const c of codes.keys()) codes.set(c, 1e6)
    return new Response('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>DalyCinema</title><p>Вход подтверждён, вернитесь в приложение', { headers: { 'content-type': 'text/html; charset=utf-8' } })
  }
  // Сайт плагина впустил и возвращает человека в приложение
  if (pathname === '/' && q.get('oauth')) return new Response(null, { status: 302, headers: { location: `dalycinema://plugins?oauth=${encodeURIComponent(q.get('oauth'))}` } })
  if (!pathname.startsWith('/api/')) return new Response('Мок DalyCinema: приложению — этот адрес, флаги — /mock/flags\n')
  const path = pathname.slice(4)
  const token = /^Bearer (.+)$/.exec(req.headers.get('authorization') ?? '')?.[1]
  if (!OPEN.test(path) && (!token || dead.has(token))) throw new Fail(401, 'unauthorized', 'нужно войти')

  if (req.headers.get('upgrade')?.toLowerCase() === 'websocket') {
    const room = /^\/rooms\/([^/]+)\/live$/.exec(path)
    if (room) await ask('GET', `/rooms/${room[1]}`)
    else if (path !== '/me/live' && (path !== '/me/changes' || flags.has('old'))) missing()
    return server.upgrade(req, { data: { path, origin: url.origin } }) ? undefined : new Response(null, { status: 400 })
  }
  if (req.method === 'GET' || req.method === 'HEAD') {
    if (path.startsWith('/images/')) return image(path.slice(8))
    if (path.startsWith('/trailers/')) return ranged(req, join(await film(), 'trailer.mp4'), 'video/mp4')
    const play = /^(\/(playback|offline)\/([^/]+))\/((?:file|hls|subs|board)\b.*)$/.exec(path)
    if (play) {
      while (play[2] === 'offline' && copy(copies.get(play[3]) ?? missing()).state !== 'ready') await sleep(500)
      return media(req, `/api${play[1]}`, play[4], q)
    }
    if (LIVE.test(path)) return live(path, q, url.origin)
    // Выгрузка списков — настоящий файл, его же можно загрузить обратно
    const kind = /^\/lists\/export\/(json|mal|letterboxd|imdb)$/.exec(path)?.[1]
    if (kind) return new Response(kind === 'json' ? '{"app":"dalycinema","titles":[]}' : kind === 'mal' ? '<?xml version="1.0"?><myanimelist/>' : 'Title,Year\n', { headers: { 'content-type': 'application/octet-stream' } })
  }
  const type = req.headers.get('content-type') ?? ''
  const raw = req.body ? await req.blob() : null
  const body = !raw?.size ? undefined : type.includes('json') ? JSON.parse(await raw.text()) : new Blob([raw], { type })
  const hit = own.filter(([m, re]) => (m === '*' || m === req.method) && re.test(path))
  for (const [, re, fn] of hit) {
    const v = await fn(re.exec(path), body ?? {}, token)
    if (v !== own) return json(local(v, url.origin))
  }
  return json(local(await ask(req.method, path, body, q), url.origin))
}

await load()
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: Number(args.port),
  // Медленные сценарии молчат по минуте
  idleTimeout: 255,
  async fetch(req, server) {
    const url = new URL(req.url)
    const res = await answer(req, server, url).catch(failure)
    if (args.verbose || res?.status >= 400) console.log(res?.status ?? 'ws', req.method, url.pathname + url.search)
    return res
  },
  websocket: {
    open(ws) {
      sockets.add(ws)
      if (ws.data.path === '/me/changes') return void listeners.add(ws)
      const s = ws.data.line = mock.socket(ws.data.path)
      ws.data.early = []
      s.onopen = () => { ws.data.early.splice(0).forEach(m => s.send(m)) }
      s.onmessage = e => ws.send(JSON.stringify(local(JSON.parse(e.data), ws.data.origin)))
      s.onclose = () => ws.close(1000)
    },
    message(ws, m) {
      if (listeners.has(ws)) return
      try { JSON.parse(m) }
      catch { return }
      // До «открыто» мок сказанного не слышит
      if (ws.data.line.readyState) ws.data.line.send(`${m}`)
      else ws.data.early.push(`${m}`)
    },
    close(ws) { sockets.delete(ws); listeners.delete(ws); ws.data.line?.close() },
  },
})
console.log(`Мок DalyCinema: ${server.url} (эмулятор Android — http://10.0.2.2:${server.port})`)
if (!args['no-video']) film().catch(e => console.error('Ролика не будет:', e.message))
