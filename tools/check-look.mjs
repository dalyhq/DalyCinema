#!/usr/bin/env node
// Осмотр раздач: название обещает одно, внутри другое. Свой источник отдаёт свои раздачи с настоящими и пустыми файлами.
//   node tools/check-look.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { createServer } from 'node:http'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, seed, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const NAME = 'Quiet Beacon'
/** Настоящий MKV; хвост шумом — чтобы файл весил как серия и было видно, сколько из него прочитано */
function video(size, tracks, mb = 0) {
  const file = join(tmp, `${size}-${tracks.length}-${mb}.mkv`)
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `testsrc2=s=${size}:r=24:d=${mb ? 60 : 4}`, ...tracks.flatMap((_, i) => ['-f', 'lavfi', '-i', `sine=${220 * (i + 1)}:d=${mb ? 60 : 4}`]),
    '-map', '0', ...tracks.flatMap((_, i) => ['-map', `${i + 1}`]), '-c:v', 'libx264', '-preset', 'ultrafast', ...(mb ? ['-b:v', `${mb * 8 / 60}M`, '-minrate', `${mb * 8 / 60}M`, '-maxrate', `${mb * 8 / 60}M`, '-bufsize', '4M', '-x264-params', 'nal-hrd=cbr'] : []), '-pix_fmt', 'yuv420p', '-c:a', 'aac',
    ...tracks.flatMap(([lang, title], i) => [`-metadata:s:a:${i}`, `language=${lang}`, `-metadata:s:a:${i}`, `title=${title}`]), file])
  return readFileSync(file)
}
const mark = (data, n) => Buffer.concat([data, Buffer.from([0xec, 0x81, n])])
const eps = (tag, data, list = [1, 2, 3]) => list.map(n => ({ path: `Quiet.Beacon.S01E0${n}.${tag}.mkv`, data: mark(data, n) }))

const good = video('1920x800', [['rus', 'Дубляж | Северный'], ['rus', 'MVO | LostFilm'], ['eng', 'Original']])
const small = video('640x360', [['eng', 'Original']])
const plain = video('1280x720', [['rus', 'MVO | Jaskier']])
const heavy = video('1280x720', [['rus', 'MVO | Южный']], 90)
const labs = {
  // Название молчит об озвучке, а она есть, и две
  hidden: await seed('Quiet Beacon S01 a', eps('WEB', good)),
  // Обещает 1080p и дубляж — внутри 360p без перевода
  liar: await seed('Quiet Beacon S01 b', eps('1080p', small)),
  // Обещает сезон, а второй серии нет
  short: await seed('Quiet Beacon S01 c', eps('720p', plain, [1, 3])),
  disc: await seed('Quiet Beacon S01 d', [{ path: 'BDMV/index.bdmv', data: Buffer.alloc(200_000, 1) }, { path: 'BDMV/STREAM/00001.m2ts', data: Buffer.alloc(3_000_000, 2) }]),
  // Тяжёлая: сколько мегабайт стоит осмотр
  heavy: await seed('Quiet Beacon S01 e', eps('HDTV', heavy, [1, 2]), { piece: 1 << 20 }),
  dead: await seed('Quiet Beacon S01 f', eps('BDRip', mark(plain, 9))),
}
// Раздающих нет, а описание есть
const gone = labs.dead.torrent()
labs.dead.close()
labs.dead.torrent = () => gone
const rows = [
  ['liar', `${NAME} S01 1080p BluRay | Дублированный`, 90],
  ['dead', `${NAME} S01 1080p BDRip MVO`, 70],
  ['disc', `${NAME} S01 1080p BluRay MVO`, 60],
  ['short', `${NAME} S01 720p WEB-DL MVO`, 40],
  ['heavy', `${NAME} S01 720p HDTV MVO`, 30],
  ['hidden', `${NAME} S01 1080p WEB-DL`, 20],
]
let asked = 0
let served = 0
const early = []
const site = createServer((q, r) => {
  const u = new URL(q.url, 'http://x')
  const file = /^\/t\/(\w+)/.exec(u.pathname)?.[1]
  if (file) { served++; early.push(file); r.end(labs[file].torrent()); return }
  asked++
  const at = new Date(Date.now() - 864e5).toUTCString()
  r.setHeader('content-type', 'application/rss+xml')
  r.end(`<rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>${rows.map(([k, title, seeders]) => `<item><title>${title}</title><guid>${k}</guid><pubDate>${at}</pubDate><enclosure url="http://127.0.0.1:${site.address().port}/t/${k}?passkey=SECRETKEY" length="${labs[k].size + 4e9}" type="application/x-bittorrent"/><torznab:attr name="seeders" value="${seeders}"/><torznab:attr name="peers" value="${seeders}"/></item>`).join('')}</channel></rss>`)
})
await new Promise(ok => site.listen(0, '127.0.0.1', ok))

/** Поток событий до конца или до обрыва */
async function listen(api, path, on = () => {}, signal) {
  const out = []
  const res = await fetch(base + path, { headers: { cookie: api.cookie, accept: 'text/event-stream' }, signal })
  if (!res.ok) throw new Error(`${path}: ${res.status}`)
  let buf = ''
  try {
    for await (const chunk of res.body.pipeThrough(new TextDecoderStream())) {
      buf += chunk
      for (let i; (i = buf.indexOf('\n\n')) >= 0; buf = buf.slice(i + 2)) {
        const event = /^event: ?(.*)$/m.exec(buf.slice(0, i))?.[1]
        const data = /^data: ?(.*)$/m.exec(buf.slice(0, i))?.[1]
        if (event) { out.push({ event, data: JSON.parse(data) }); await on(out.at(-1)) }
      }
    }
  }
  catch (e) { if (e.name !== 'AbortError') throw e }
  return out
}

let failed = false
const undo = []
try {
  const api = await client(base)
  // Вход у клиента свой, потоку нужна та же cookie
  const login = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'content-type': 'application/json', 'origin': env.DALYCINEMA_PUBLIC_URL }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
  api.cookie = login.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
  const clean = async () => { for (const d of (await api('GET', '/api/downloads')).json) await api('DELETE', `/api/downloads/${d.id}`) }
  await clean()
  undo.push(clean)
  const titleId = sql(`INSERT INTO titles (kind, title, original_title, sort_title, year) VALUES ('series', 'Тихий маяк', '${NAME}', 'тихий маяк', 2019) RETURNING id;`).split('\n')[0]
  undo.push(() => sql(`DELETE FROM titles WHERE id = '${titleId}';`))
  sql(`INSERT INTO seasons (title_id, number) VALUES ('${titleId}', 1); INSERT INTO episodes (title_id, season, number) SELECT '${titleId}', 1, n FROM generate_series(1, 3) n;`)
  const source = (await api('POST', '/api/admin/indexers', { name: 'Проверочный', kind: 'torznab', url: `http://127.0.0.1:${site.address().port}/api`, enabled: true })).json
  undo.push(() => api('DELETE', `/api/admin/indexers/${source.id}`))

  // База проверки живёт между прогонами, а помнить прошлый ей незачем
  sql('DELETE FROM looks; DELETE FROM look_links;')
  const at = Date.now()
  const live = await listen(api, `/api/titles/${titleId}/releases/live?season=1`)
  const searchMs = Date.now() - at
  const found = live.filter(e => e.event === 'items').flatMap(e => e.data.items)
  const key = r => rows.find(x => x[1] === r.title)[0]
  need(found.length === rows.length && early.every(k => k === 'liar') && served <= 1, `поиск осмотра не ждёт: ${searchMs} мс, заранее взята только лучшая`)
  need(!live.some(e => e.event === 'look'), 'старый клиент в потоке поиска ничего нового не увидит')
  const best = found.find(r => r.id === live.at(-1).data.best)
  need(key(best) === 'liar', 'по названиям лучшая — та, что врёт')

  const from = Date.now()
  const events = await listen(api, `/api/titles/${titleId}/releases/look?season=1`)
  const lookMs = Date.now() - from
  const end = events.at(-1).data
  const now = new Map(events.filter(e => e.event === 'items').flatMap(e => e.data.items).map(r => [key(r), r]))
  need(events.some(e => e.event === 'look' && e.data.total === 6) && end.order.length, `осмотрено ${now.size} за ${lookMs} мс`)
  console.log(`  по порядку: ${events.filter(e => e.event === 'items').map(e => `${key(e.data.items[0])} ${e.data.tookMs} мс (отклик ${e.data.items[0].inside.answeredMs}, чтение ${e.data.items[0].inside.readMs})`).join(', ')}`)
  const { hidden, liar, short, disc, heavy: big, dead } = Object.fromEntries(now)
  need(hidden.langs.includes('ru') && hidden.studios.includes('LostFilm') && hidden.voice === 'dub', `озвучка, о которой название молчало: ${hidden.studios}`)
  need(hidden.height === 1080 && hidden.inside.width === 1920 && hidden.inside.audio.length === 3, '1920×800 — это 1080p, все три дорожки на месте')
  need(liar.height === 360 && !liar.langs.includes('ru') && !liar.voice, 'обещанных 1080p и дубляжа нет — так и сказано')
  need(short.episodes.from === 1 && short.episodes.to === 3 && short.inside.files === 2, 'состав прочитан из файлов')
  need(/диск/.test(disc.rejected) && disc.inside.state === 'disc', `образ диска: «${disc.rejected}»`)
  need(dead.inside.state === 'silent' && !dead.rejected, 'никто не ответил — отмечено, но взять можно')
  need(end.best === hidden.id && end.order.at(-1) === dead.id, 'лучшая теперь та, где всё есть, молчащая — в конце')
  need(big.inside.state === 'checked' && big.inside.audio[0].studio !== null, 'тяжёлая прочитана')
  const mb = b => (b / 1048576).toFixed(1)
  console.log(`  отдано при осмотре: ${Object.entries(labs).map(([k, l]) => `${k} ${mb(l.sent.bytes)} из ${mb(l.size)}`).join(', ')} МБ; начало тяжёлой за ${big.inside.readMs} мс`)
  need(labs.heavy.sent.bytes < 50 * 1048576, `осмотр 90-мегабайтной серии стоит ${mb(labs.heavy.sent.bytes)} МБ`)

  // Личный ключ источника никуда не попал
  const kept = sql(`SELECT coalesce(string_agg(l::text, ' '), '') || (SELECT coalesce(string_agg(k::text, ' '), '') FROM look_links k) FROM looks l;`)
  need(kept.includes('checked') && !/SECRETKEY|passkey|http/.test(kept), 'в памяти только факты и хеш: ни ссылок, ни ключа')
  need(!JSON.stringify([...live, ...events]).includes('SECRETKEY'), 'и клиенту ключ не отдан')

  // Второй раз — сразу
  const before = served
  const t2 = Date.now()
  const again = await listen(api, `/api/titles/${titleId}/releases/live?season=1`)
  const seen = again.filter(e => e.event === 'items').flatMap(e => e.data.items)
  need(seen.filter(r => r.inside?.state === 'checked').length === 4 && key(seen.find(r => r.id === again.at(-1).data.best)) === 'hidden', `повторный поиск знает всё сразу (${Date.now() - t2} мс)`)
  const repeat = await listen(api, `/api/titles/${titleId}/releases/look?season=1`)
  need(repeat.length === 1 && served === before, 'и осматривать заново нечего')
  const old = (await api('GET', `/api/titles/${titleId}/releases?season=1`)).json
  need(old.items.find(r => r.recommended)?.title === rows[5][1], 'обычный ответ без потока тоже знает')
  const two = (await api('GET', `/api/admin/titles/${titleId}/releases?season=1&episode=2`)).json
  need(two.items.find(r => key(r) === 'short').rejected === 'внутри нет серии 2', 'второй серии нет — раздача для неё не годится')

  // Гость не виден среди загрузок и становится обычной раздачей, когда её выбрали
  need((await api('GET', '/api/downloads')).json.length === 0, 'осмотренное не числится в загрузках')
  const had = labs.hidden.sent.bytes
  const d = (await api('POST', '/api/downloads', { source: old.items.find(r => key(r) === 'hidden').source, keep: false, titleId, season: 1, episode: 1 })).json
  const list = await until(async () => { const l = (await api('GET', `/api/titles/${titleId}/episodes?season=1`)).json; return l[0]?.available && l }, 20_000, 'серия появилась')
  const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
  const s = (await api('POST', '/api/playback', { titleId, episodeId: list[0].id, caps })).json
  need(s.version.audio.length === 3, 'выбранная осмотренная играет')
  await api('DELETE', `/api/playback/${s.id}`)
  console.log(`  до выбора с неё взято ${mb(had)} МБ, после — ещё ${mb(labs.hidden.sent.bytes - had)}`)

  // Выключатель
  await api('PATCH', '/api/admin/settings', { lookInside: false })
  undo.push(() => api('PATCH', '/api/admin/settings', { lookInside: true }))
  sql(`DELETE FROM looks; DELETE FROM look_links;`)
  await listen(api, `/api/titles/${titleId}/releases/live?season=1`)
  need((await listen(api, `/api/titles/${titleId}/releases/look?season=1`)).length === 1 && served === before, 'выключенный осмотр никуда не ходит')
  await api('PATCH', '/api/admin/settings', { lookInside: true })

  // Ушёл посреди осмотра — осмотр прекратился
  const ctl = new AbortController()
  await listen(api, `/api/titles/${titleId}/releases/look?season=1`, (e) => { if (e.event === 'look') ctl.abort() }, ctl.signal)
  await sleep(1500)
  const active = Number(sql(`SELECT count(*) FROM look_links;`))
  need(active <= 6, `закрытое окно прерывает осмотр (успели ${active})`)

  // Слежение: профиль хочет 1080p и русский, по названию первая — та, что врёт
  sql('DELETE FROM looks; DELETE FROM look_links;')
  await clean()
  const profile = (await api('POST', '/api/admin/profiles', { name: 'Проверка осмотра', heights: [1080], langs: ['ru'], requireLang: true, maxGbPerHour: 1000 })).json
  undo.push(() => api('DELETE', `/api/admin/profiles/${profile.id}`))
  await api('PUT', `/api/titles/${titleId}/follow`, { mode: 'all', action: 'watch', profileId: profile.id })
  undo.push(() => api('DELETE', `/api/titles/${titleId}/follow`))
  const round = await api('POST', `/api/titles/${titleId}/follow/search`).then(r => r.json, e => ({ message: e.message, taken: [] }))
  const story = sql(`SELECT release || ' → ' || coalesce(reason, '') FROM history WHERE title_id = '${titleId}' ORDER BY at;`).split('\n')
  const taken = await until(async () => { const l = (await api('GET', '/api/downloads')).json; return l.length && l }, 30_000, `слежение взяло раздачу: ${JSON.stringify(round)} ${story.join(' | ')}`)
  need(taken.length === 1 && /Quiet Beacon S01 a/.test(taken[0].name), `слежение взяло честную (${taken[0].name})`)
  const told = story.find(x => x.startsWith(rows[0][1]))
  need(/на самом деле/.test(told), `и записало, чем не подошла первая: «${told}»`)
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo.reverse()) try { await f() } catch (e) { console.error(e.message) }
site.close(); site.closeAllConnections()
for (const [k, l] of Object.entries(labs)) if (k !== 'dead') l.close()
rmSync(tmp, { recursive: true })
process.exit(failed ? 1 : 0)
