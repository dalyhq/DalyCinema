#!/usr/bin/env node
// Проверка живого сервера на демо-медиатеке: каждый маршрут отвечает и отвечает осмысленно.
//   node tools/check-api.mjs [http://localhost:8500]
// Пароль администратора берётся из .env и нигде не печатается. Всё изменённое возвращается назад.
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { isDeepStrictEqual } from 'node:util'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const base = process.argv[2] ?? 'http://localhost:8500'
const env = Object.fromEntries(readFileSync(resolve(root, '.env'), 'utf8').split('\n').filter(l => /^[A-Z_]+=/.test(l)).map(l => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1).trim()]))
let cookie = ''
let passed = 0
const failures = []

async function raw(method, path, body, headers = {}) {
  const res = await fetch(base + path, { method, redirect: 'manual', headers: { cookie, origin: env.DALYCINEMA_PUBLIC_URL, ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...headers }, body: body === undefined ? undefined : JSON.stringify(body) })
  const text = await res.text()
  let json = null
  try { json = JSON.parse(text) } catch {}
  return { status: res.status, headers: res.headers, text, json }
}
/** Запрос с ожидаемым кодом и проверкой ответа */
async function ok(method, path, { body, status = method === 'GET' ? 200 : 204, that = () => true, name = '', headers } = {}) {
  const r = await raw(method, path, body, headers)
  let good = r.status === status
  let why = good ? '' : `ждали ${status}, пришло ${r.status}`
  if (good) try { good = Boolean(await that(r.json, r)); why = good ? '' : 'ответ не тот' } catch (e) { good = false; why = e.message }
  if (good) passed++
  else failures.push(`${method} ${path.slice(0, 90)} ${name} — ${why}: ${r.text.slice(0, 260)}`)
  return r.json
}

// ─── Вход ───
await ok('GET', '/api/me', { status: 401, name: 'без входа' })
await ok('GET', '/api/titles', { status: 401, name: 'без входа' })
await ok('GET', '/api/apps', { that: a => Array.isArray(a.apps) && a.appStore !== undefined, name: 'без входа' })
await ok('GET', '/api/apps/DalyCinema-0.0-0.apk', { status: 404, name: 'без входа' })
await ok('POST', '/api/auth/password', { body: { password: 'не тот' }, status: 401 })
{
  const r = await raw('POST', '/api/auth/password', { password: env.DALYCINEMA_ADMIN_PASSWORD })
  if (r.status !== 204) { console.error(`Не удалось войти: ${r.status} ${r.text}`); process.exit(1) }
  cookie = r.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
}
const me = await ok('GET', '/api/me', { that: m => m.roles.includes('admin') })
await ok('PATCH', '/api/me/settings', { status: 403, body: {}, headers: { origin: 'https://evil.example' }, name: 'чужой сайт' })
const settings = me.settings
await ok('PATCH', '/api/me/settings', { status: 200, body: { autoplayNext: !settings.autoplayNext }, that: s => s.autoplayNext === !settings.autoplayNext })
await ok('PATCH', '/api/me/settings', { status: 200, body: { autoplayNext: settings.autoplayNext }, that: s => isDeepStrictEqual(s, settings) })
const device = await ok('POST', '/api/auth/device/start', { status: 200, body: { name: 'Проверка', platform: 'tvos' }, that: d => d.userCode && d.deviceCode })
await ok('GET', `/api/auth/device/${device.userCode}`, { that: d => d.name === 'Проверка' })
await ok('POST', '/api/auth/device/poll', { status: 200, body: { deviceCode: device.deviceCode }, that: d => d.status === 'pending' })
await ok('POST', `/api/auth/device/${device.userCode}/approve`)
const token = await ok('POST', '/api/auth/device/poll', { status: 200, body: { deviceCode: device.deviceCode }, that: d => d.status === 'ok' && d.token })
await ok('GET', '/api/me', { headers: { cookie: '', authorization: `Bearer ${token.token}` }, that: m => m.id === me.id, name: 'по токену' })
// Вход по QR-коду: ключ годится один раз, чужой код не виден и не отзывается
const pass = await ok('POST', '/api/auth/device/offer', { status: 200, that: o => o.url.includes('/link#') && o.expiresInMs > 60_000 })
await ok('GET', `/api/auth/device/offer/${pass.id}`, { that: o => o.device === null, name: 'код ждёт' })
const key = pass.url.split('#')[1]
await ok('POST', '/api/auth/device/accept', { status: 404, body: { key: `${key}x`, name: 'Проверка', platform: 'quest' }, name: 'чужой ключ' })
const entered = await ok('POST', '/api/auth/device/accept', { status: 200, headers: { cookie: '' }, body: { key, name: 'Проверка', platform: 'quest' }, that: d => d.token })
await ok('POST', '/api/auth/device/accept', { status: 404, body: { key, name: 'Проверка', platform: 'quest' }, name: 'второй раз' })
await ok('GET', '/api/me', { headers: { cookie: '', authorization: `Bearer ${entered.token}` }, that: m => m.id === me.id, name: 'по коду с сайта' })
await ok('GET', `/api/auth/device/offer/${pass.id}`, { that: o => o.device?.platform === 'quest', name: 'сайт знает, кто вошёл' })
const unused = await ok('POST', '/api/auth/device/offer', { status: 200 })
await ok('DELETE', `/api/auth/device/offer/${unused.id}`)
await ok('POST', '/api/auth/device/accept', { status: 404, body: { key: unused.url.split('#')[1], name: 'Проверка', platform: 'quest' }, name: 'отозванный код' })
const devices = await ok('GET', '/api/me/devices', { that: d => d.some(x => x.name === 'Проверка') })
for (const d of devices.filter(d => d.name === 'Проверка')) await ok('DELETE', `/api/me/devices/${d.id}`)
await ok('GET', '/api/me', { status: 401, headers: { cookie: '', authorization: `Bearer ${token.token}` }, name: 'после отзыва' })

// ─── Каталог ───
const all = (await ok('GET', '/api/titles?limit=100&sort=title', { that: p => p.items.length >= 18 })).items
const by = name => all.find(t => t.title === name) ?? (failures.push(`нет тайтла «${name}»`), {})
const list = (q, that) => ok('GET', `/api/titles?${q}`, { that: p => that(p.items, p) })
await list('kind=movie&anime=false', i => i.length >= 8 && i.every(t => t.kind === 'movie' && !t.anime))
await list('kind=series&anime=false', i => i.length >= 5)
await list('anime=true', i => i.length >= 5 && i.every(t => t.anime))
await list('year=2024-2026', i => i.length && i.every(t => t.year >= 2024))
await list('year=2023', i => i.length && i.every(t => t.year === 2023))
await list('minRating=8', i => i.length && i.every(t => t.rating >= 8))
for (const sort of ['added', 'title', 'year', 'rating']) for (const order of ['asc', 'desc']) await list(`sort=${sort}&order=${order}&limit=5`, i => i.length === 5)
{
  const seen = new Set()
  let cursor = ''
  for (let n = 0; n < 9; n++) {
    const p = await ok('GET', `/api/titles?sort=year&limit=5${cursor && `&cursor=${encodeURIComponent(cursor)}`}`)
    p?.items.forEach(t => seen.add(t.id))
    if (!(cursor = p?.nextCursor ?? '')) break
  }
  if (seen.size !== all.length) failures.push(`листание: увидели ${seen.size} из ${all.length}`)
}
const genres = await ok('GET', '/api/genres', { that: g => g.length > 3 && g[0].count > 0 })
await list(`genre=${encodeURIComponent(genres[0].name)}&limit=100`, i => i.length === genres[0].count)
await ok('GET', `/api/search?q=${encodeURIComponent('станция')}`, { that: r => r.titles[0]?.title === 'Станция Сайто' })
await ok('GET', `/api/search?q=${encodeURIComponent('стнация сайт')}`, { that: r => r.titles.some(t => t.title === 'Станция Сайто'), name: 'опечатка' })
for (const [q, name] of [['стнация', 'перестановка букв'], ['cnfywbz', 'раскладка'], ['ыфшещ', 'раскладка наоборот']]) await ok('GET', `/api/search?q=${encodeURIComponent(q)}`, { that: r => r.titles[0]?.title === 'Станция Сайто', name })
await ok('GET', `/api/search?q=${encodeURIComponent('бессмыслица')}`, { that: r => r.titles.length === 0, name: 'ничего похожего' })
await ok('GET', '/api/search?q=saito', { that: r => r.titles[0]?.title === 'Станция Сайто', name: 'оригинал' })
await ok('GET', '/api/search?q=%25_', { that: r => r.titles.length === 0, name: 'спецсимволы' })
for (const s of ['all', 'movies', 'series', 'anime']) await ok('GET', `/api/home?section=${s}`, { that: h => h.shelves.length > 0 })

const saito = await ok('GET', `/api/titles/${by('Станция Сайто').id}`, { that: t => t.seasons.length === 1 && t.cast.length && t.versions.length && t.target })
await ok('GET', '/api/titles/00000000-0000-0000-0000-000000000000', { status: 404 })
await ok('GET', '/api/titles/мусор', { status: 400 })
const episodes = await ok('GET', `/api/titles/${saito.id}/episodes?season=1`, { that: e => e.length === 6 && e.every((x, i) => x.number === i + 1) })
await ok('GET', `/api/titles/${saito.id}/similar`, { that: s => Array.isArray(s) && !s.some(t => t.id === saito.id) })
await ok('GET', `/api/titles/${saito.id}/versions?episode=${episodes[1].id}`, { that: v => v.versions[0].audio.length === 3 && v.selection.audioTrackId })
const person = await ok('GET', `/api/people/${saito.cast[0].id}`, { that: p => p.name && p.titles.length })
void person
await ok('GET', saito.poster.url ?? saito.poster, { that: (_, r) => r.headers.get('content-type').startsWith('image/') })

// ─── Отметки человека ───
await ok('PUT', `/api/titles/${saito.id}/list`)
await list('inList=true', i => i.some(t => t.id === saito.id))
await ok('DELETE', `/api/titles/${saito.id}/list`)
await list('inList=true', i => !i.some(t => t.id === saito.id))
await ok('PUT', `/api/titles/${saito.id}/rating`, { body: { value: 1 } })
await ok('GET', `/api/titles/${saito.id}`, { that: t => t.liked === 1 })
await ok('PUT', `/api/titles/${saito.id}/rating`, { body: { value: 5 }, status: 400 })
await ok('PUT', `/api/titles/${saito.id}/rating`, { body: { value: 0 } })
const lastCar = by('Высота')
await ok('PUT', `/api/titles/${lastCar.id}/watched`, { body: { watched: true } })
await list('watched=true&limit=100', i => i.some(t => t.id === lastCar.id))
await list('watched=false&limit=100', i => !i.some(t => t.id === lastCar.id))
await ok('PUT', `/api/titles/${lastCar.id}/watched`, { body: { watched: false } })
const aoi = await ok('GET', `/api/titles/${by('Мост над Аои').id}`)
const aoiEpisodes = await ok('GET', `/api/titles/${aoi.id}/episodes?season=1`)
await ok('PUT', `/api/titles/${aoi.id}/watched`, { body: { watched: true, episodeId: aoiEpisodes[0].id } })
await ok('GET', `/api/titles/${aoi.id}`, { that: t => t.target.episode === 2, name: 'следующая серия' })
await ok('PUT', `/api/titles/${aoi.id}/watched`, { body: { watched: true, season: 1 } })
await ok('GET', `/api/titles/${aoi.id}/episodes?season=1`, { that: e => e.every(x => x.watched), name: 'сезон просмотрен' })
await ok('PUT', `/api/titles/${aoi.id}/watched`, { body: { watched: false } })
await ok('GET', `/api/titles/${aoi.id}/episodes?season=1`, { that: e => e.every(x => !x.watched), name: 'отметки сняты' })

// ─── Просмотр, прогресс, статистика ───
const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
const play = await ok('POST', '/api/playback', { status: 200, body: { titleId: aoi.id, episodeId: aoiEpisodes[0].id, caps }, that: s => s.url && s.version && typeof s.findSubtitles === 'boolean' })
await ok('POST', `/api/playback/${play.id}/progress`, { body: { positionMs: 100_000, state: 'playing' } })
await ok('GET', `/api/titles/${aoi.id}`, { that: t => t.target.positionMs === 100_000 })
await ok('GET', '/api/home?section=all', { that: h => JSON.stringify(h.shelves.find(r => r.id === 'continue') ?? '').includes(aoi.id), name: '«Продолжить»' })
{
  // Продолжение с середины: плеер просит заголовки и сегменты разом, и ждать никто не должен
  const late = await ok('POST', '/api/playback', { status: 200, body: { titleId: aoi.id, episodeId: aoiEpisodes[0].id, caps }, name: 'с середины' })
  const at = `/api/playback/${late.id}/hls`
  // Субтитры внутри потока: Safari — с подписями для человека, приложениям Apple — с id, обычному плееру — никаких
  const texts = late.subtitles.filter(t => t.format !== 'bitmap').map(t => t.id)
  const lines = (r, type) => r.text.split('\n').filter(l => l.startsWith(`#EXT-X-MEDIA:TYPE=${type}`))
  const named = (r, type) => lines(r, type).map(l => /NAME="([^"]*)"/.exec(l)[1])
  await ok('GET', late.url, { that: (_, r) => !lines(r, 'SUBTITLES').length && lines(r, 'AUDIO').length === late.version.audio.length })
  await ok('GET', `${late.url}?captions=1`, { that: (_, r) => texts.length && isDeepStrictEqual(named(r, 'SUBTITLES'), texts) && named(r, 'AUDIO').every(n => late.version.audio.some(t => t.id === n)) })
  await ok('GET', `${late.url}?native=1`, { that: (_, r) => named(r, 'SUBTITLES').length === texts.length && !named(r, 'SUBTITLES').some(n => texts.includes(n)) })
  await ok('GET', `${at}/${texts[0]}/index.m3u8`, { that: (_, r) => r.text.includes('#EXTINF') })
  await raw('GET', late.url)
  const tracks = ['v', ...late.version.audio.map(a => a.id)]
  const started = Date.now()
  await Promise.all(tracks.flatMap(t => ['init.mp4', '16.m4s', '17.m4s'].map(f => ok('GET', `${at}/${t}/${f}`, { name: 'разом' }))))
  // Перемотка туда и обратно, пока прошлые запросы ещё висят
  await Promise.all(tracks.flatMap(t => [30, 2, 40].map(n => ok('GET', `${at}/${t}/${n}.m4s`, { name: 'метания' }))))
  if (Date.now() - started > 8000) failures.push(`сегменты разом: ${Date.now() - started} мс`)
  // Дорожку сменили и вернули: помнить надо последнее
  const [a, b] = late.version.audio
  if (b) for (const x of [b, a]) await ok('POST', `/api/playback/${late.id}/progress`, { body: { positionMs: 101_000, state: 'playing', audioTrackId: x.id } })
}
await ok('GET', '/api/admin/system', { that: s => JSON.stringify(s).includes('Мост над Аои'), name: 'кто смотрит' })
await ok('DELETE', `/api/continue/${aoi.id}`)
await ok('GET', '/api/home?section=all', { that: h => !JSON.stringify(h.shelves.find(r => r.id === 'continue') ?? '').includes(aoi.id), name: 'убрано из «Продолжить»' })
await ok('DELETE', `/api/playback/${play.id}`)
await ok('GET', play.url, { status: 404, name: 'сеанс закрыт' })
await ok('PUT', `/api/titles/${aoi.id}/watched`, { body: { watched: false } })
for (const p of ['month', 'year', 'all']) await ok('GET', `/api/stats?period=${p}&tz=Europe/Berlin`, { that: s => s.hours.length === 7 && s.hours.every(d => d.length === 24) })
await ok('GET', '/api/stats?period=month&tz=Нигде', { status: 400, name: 'неизвестный пояс' })
await ok('GET', '/api/history', { that: h => Array.isArray(h.items) })

// ─── Админка ───
const libs = await ok('GET', '/api/admin/libraries', { that: l => l.length === 3 && l.every(x => x.fileCount > 0) })
await ok('GET', '/api/libraries', { that: l => l.length === 3 })
await ok('POST', '/api/admin/libraries', { status: 400, body: { name: 'Чужое', kind: 'movies', path: '/etc' } })
await ok('GET', '/api/admin/fs?path=/etc', { status: 400, name: 'за пределами медиа' })
await ok('GET', `/api/admin/fs?path=${encodeURIComponent(libs[0].path)}`, { that: f => f.dirs.length > 0 && f.parent !== null })
await ok('POST', `/api/admin/libraries/${libs[0].id}/scan`, { status: 202 })
for (const s of ['uncertain', 'unmatched', 'matched']) await ok('GET', `/api/admin/files?state=${s}`, { that: p => p.items.length > 0 })
await ok('GET', '/api/admin/studios', { that: s => s.some(x => x.name === 'StudioBand') })
await ok('GET', '/api/studios', { that: s => s.length > 0 })
await ok('GET', '/api/admin/users', { that: u => u.items.some(x => x.id === me.id && x.maxAge === null && x.libraryIds === null && x.status === 'active') && u.counts.active >= 1 })
await ok('PATCH', `/api/admin/users/${me.id}`, { status: 200, body: {}, that: u => u.id === me.id && u.maxAge === null })
await ok('PATCH', `/api/admin/users/${me.id}`, { status: 400, body: { maxAge: 7 } })
await ok('GET', '/api/admin/jobs', { that: j => Array.isArray(j.failed) })
await ok('GET', '/api/admin/settings', { that: s => !JSON.stringify(s).match(/[0-9a-f]{32}/) })
const old = saito.overview
await ok('PATCH', `/api/admin/titles/${saito.id}`, { status: 200, body: { overview: 'Проверка' }, that: t => t.overview === 'Проверка' })
await ok('PATCH', `/api/admin/titles/${saito.id}`, { status: 200, body: { overview: old }, that: t => t.overview === old })
const version = saito.versions[0]
const marks = await ok('PUT', `/api/versions/${version.id}/markers`, { status: 400, body: { markers: [{ type: 'opening', startMs: 5, endMs: 1 }] } })
void marks
const late = version.audio.find(a => a.external)
await ok('PUT', `/api/versions/${version.id}/audio-offset`, { body: { audioTrackId: late.id, offsetMs: 500 } })
await ok('GET', `/api/titles/${saito.id}`, { that: t => t.versions[0].audio.find(a => a.id === late.id).offsetMs === 500 })
await ok('PUT', `/api/versions/${version.id}/audio-offset`, { body: { audioTrackId: late.id, offsetMs: 0 } })
const lines = version.subtitles[0]
await ok('PUT', `/api/versions/${version.id}/subtitle-offset`, { body: { trackId: lines.id, ms: -300 } })
await ok('GET', `/api/titles/${saito.id}`, { that: t => t.versions.some(v => v.subtitles.some(s => s.id === lines.id && s.offsetMs === -300 && s.uploaded === false)) })
await ok('PUT', `/api/versions/${version.id}/subtitle-offset`, { body: { trackId: lines.id, ms: 0 } })
await ok('POST', `/api/versions/${version.id}/subtitles`, { status: 400, body: { not: 'subtitles' } })
await ok('DELETE', `/api/subtitles/${lines.id}`, { status: 404 })
await ok('GET', '/api/downloads', { that: Array.isArray })
await ok('GET', '/api/notifications', { that: n => Array.isArray(n.items) && n.unread >= 0 })
await ok('POST', '/api/notifications/read', { body: { ids: [] } })
const bell = await ok('POST', '/api/admin/webhooks', { status: 200, body: { name: 'Проверка', url: 'https://hooks.example/secret', format: 'json', events: ['problem', 'problem'], enabled: false }, that: h => h.url === 'hooks.example' && h.events.length === 1 && h.lastError === null })
await ok('PATCH', `/api/admin/webhooks/${bell.id}`, { status: 200, body: { events: ['episode'] }, that: h => h.url === 'hooks.example' && h.name === 'Проверка' })
await ok('DELETE', `/api/admin/webhooks/${bell.id}`)
await ok('GET', '/api/admin/webhooks', { that: l => !l.some(h => h.id === bell.id) })
const hall = await ok('POST', '/api/rooms', { status: 200, body: { titleId: saito.id }, that: r => r.state === 'paused' && r.episode && !r.people.length })
await ok('GET', '/api/rooms', { that: l => l.some(r => r.id === hall.id) })
await ok('GET', `/api/rooms/${hall.id}/live`, { status: 400, name: 'без WebSocket' })
await ok('DELETE', `/api/rooms/${hall.id}`)
await ok('GET', `/api/rooms/${hall.id}`, { status: 404 })
const picks = await ok('POST', '/api/collections', { status: 200, body: { title: 'Проверка' }, that: c => c.mine && !c.shared && c.count === 0 })
await ok('PUT', `/api/collections/${picks.id}/titles/${saito.id}`)
await ok('GET', '/api/collections', { that: l => l.find(c => c.id === picks.id).posters.length === 1 })
await ok('GET', `/api/collections/${picks.id}`, { that: c => c.items[0].id === saito.id })
await ok('PATCH', `/api/collections/${picks.id}`, { status: 200, body: { shared: true, order: [saito.id] }, that: c => c.shared && c.count === 1 })
await ok('DELETE', `/api/collections/${picks.id}/titles/${saito.id}`)
await ok('DELETE', `/api/collections/${picks.id}`)
await ok('GET', `/api/collections/${picks.id}`, { status: 404 })

// ─── Слежение и заявки: полный путь — в check-follow.mjs ───
const usual = (await ok('GET', '/api/admin/profiles', { that: p => p.filter(x => x.isDefault).length === 1 })).find(p => p.isDefault)
await ok('DELETE', `/api/admin/profiles/${usual.id}`, { status: 400, name: 'основной профиль не удалить' })
await ok('POST', '/api/admin/profiles', { status: 400, body: { name: 'Без высот', heights: [] } })
await ok('PATCH', `/api/admin/profiles/${usual.id}`, { status: 200, body: { minSeeders: usual.minSeeders }, that: p => p.name === usual.name })
await ok('PUT', `/api/titles/${saito.id}/follow`, { status: 400, body: { mode: 'season', action: 'watch' } })
await ok('GET', `/api/titles/${saito.id}/follow`, { that: f => f === null })
await ok('GET', '/api/calendar?from=2020-01-01&to=2020-03-01', { that: Array.isArray })
await ok('GET', '/api/calendar?from=2020-01-01&to=2021-01-01', { status: 400, name: 'слишком длинный период' })
await ok('GET', '/api/missing', { that: Array.isArray })
await ok('GET', '/api/requests', { that: Array.isArray })
await ok('GET', '/api/admin/blocklist', { that: Array.isArray })
await ok('GET', `/api/admin/history?titleId=${saito.id}`, { that: Array.isArray })
await ok('GET', '/api/releases?q=saito', { that: r => Array.isArray(r.items) })
await ok('GET', `/api/titles/${saito.id}/releases?season=1`, { that: r => Array.isArray(r.items) && r.indexers >= 0 })
await ok('GET', '/api/explore', { that: e => [e.spotlight, e.shelves, e.brands].every(Array.isArray) })
await ok('GET', '/api/explore/all?section=anime&sort=rating', { that: p => Array.isArray(p.items) && p.page === 1 })
await ok('GET', '/api/explore/genres?section=anime', { that: Array.isArray })
await ok('GET', '/api/explore/net-takoj', { status: 404 })
await ok('GET', '/api/admin/indexers', { that: Array.isArray })
// Рекомендации: полный путь — в check-taste.mjs
await ok('PUT', '/api/feedback', { body: { titleId: saito.id, value: 'more' } })
await ok('PUT', '/api/feedback', { body: { titleId: saito.id, value: null } })
await ok('PUT', '/api/feedback', { status: 400, body: { value: 'more' } })
await ok('POST', '/api/impressions', { body: [] })
await ok('GET', '/api/onboarding', { that: o => typeof o.needed === 'boolean' && Array.isArray(o.items) })
await ok('GET', '/api/taste', { that: t => [t.facets, t.people, t.decades, t.notes].every(Array.isArray) && ['off', 'learning', 'on'].includes(t.network) })
await ok('POST', '/api/pick', { status: 200, body: { minutes: 120 }, that: p => p.items.length <= 3 })
await ok('GET', '/api/pick/people', { that: Array.isArray })
await ok('GET', '/api/search/meaning?q=saito', { that: r => typeof r.ready === 'boolean' && Array.isArray(r.items) })
await ok('GET', '/api/admin/taste', { that: t => t.quality.length === 8 && t.meaning.state && t.network.state })
// Плагины: полный путь — в check-plugins.mjs
for (const list of ['', '/catalogs', '/available']) await ok('GET', `/api/admin/plugins${list}`, { that: Array.isArray })
await ok('GET', '/api/admin/agent', { that: a => typeof a.online === 'boolean' && a.token !== undefined })
// DalyHub: сервер без него живёт как прежде, а мост закрыт
await ok('GET', '/api/admin/hub', { that: h => h.connected === false && Array.isArray(h.former), name: 'не подключён' })
await ok('POST', '/api/admin/hub/pair', { status: 400, body: { url: 'не адрес', code: 'PAIR-AAAA-AAAA' } })
await ok('DELETE', '/api/admin/hub', { name: 'отключать нечего' })
await ok('GET', '/api/me/hub', { that: h => h.connected === false && h.sub === null })
await ok('GET', `/api/titles/${saito.id}/soundtrack`, { that: s => s.soundtrack === null, name: 'без Хаба' })
await ok('POST', '/api/auth/hub/code', { status: 409, body: { code: 'x', codeVerifier: 'x', name: 'Проверка', platform: 'tvos' } })
for (const path of ['manifest', `feed?sub=${me.id}`, `rooms?sub=${me.id}`, `search?sub=${me.id}&q=saito`]) await ok('GET', `/api/hub/v1/${path}`, { status: 401, headers: { cookie: '', authorization: 'Bearer not-the-token' }, name: 'чужой токен' })
await ok('POST', '/api/hub/v1/people', { status: 401, body: { sub: me.id, access: false }, name: 'без токена' })
await ok('POST', '/api/admin/plugins/inspect', { status: 400, body: { url: 'ftp://plugins.example/demo.wasm' } })
await ok('POST', '/api/admin/plugins', { status: 400, body: { token: 'нет такого' } })
await ok('POST', `/api/admin/plugins/${saito.id}/test`, { status: 404, body: {} })
await ok('GET', `/api/versions/${version.id}/subtitles/find?lang=ru`, { that: Array.isArray })
await ok('GET', `/api/admin/titles/${saito.id}/releases?q=saito`, { that: r => Array.isArray(r.items) && r.queries[0] === 'saito' })
await ok('GET', '/api/нет-такого', { status: 404 })
await ok('POST', '/api/auth/logout')
await ok('GET', '/api/me', { status: 401, name: 'после выхода' })

console.log(`Прошло: ${passed}, упало: ${failures.length}`)
failures.forEach(f => console.log('✗', f))
process.exit(failures.length ? 1 : 0)
