#!/usr/bin/env node
// Готовый 4K на живом сервере: кому можно, оценка, сама работа, что осталось от исходного — кадры, время, цвет, дорожки, —
// кому версия включается сама, пауза ради зрителя, отмена, обход медиатеки, потеря базы и удаление.
// Нужны ffmpeg, psql и сервер. Интернет не нужен. Идёт минуты: сеть считает по-настоящему.
//   node tools/check-upscale.mjs [http://localhost:8500] [сервер]
// Сервер — путь к программе: её уронят и поднимут посреди работы, уже на своём адресе. Для этого нужна отдельная база.
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { env, need, people, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = [...randomBytes(5)].map(b => String.fromCharCode(97 + b % 26)).join('')
const undo = []
const person = people(base, undo)
const boss = person(`Админ ${tag}`, 'viewer,admin')
const mira = person(`Мира ${tag}`, 'viewer')
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = boss) => ok(await as('GET', path), path)
const send = async (method, path, body, as = boss) => ok(await as(method, path, body), `${method} ${path}`)
const LONG = 600_000

// ─── Файлы ───
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const folder = join(env.DALYCINEMA_MEDIA_ROOTS.split(/[:,]/)[0], `upscale-${tag}`)
undo.unshift(async () => { rmSync(folder, { recursive: true, force: true }); rmSync(tmp, { recursive: true, force: true }) })
const ffmpeg = (...a) => execFileSync('ffmpeg', ['-v', 'error', '-y', ...a.map(String)], { maxBuffer: 1 << 28 })
const probe = (file, ...a) => JSON.parse(execFileSync('ffprobe', ['-v', 'error', '-of', 'json', ...a, file], { maxBuffer: 1 << 28 }))
const srt = join(tmp, 's.srt')
writeFileSync(srt, '1\n00:00:01,000 --> 00:00:02,000\nПервая реплика\n\n2\n00:00:03,000 --> 00:00:04,000\nВторая реплика\n')
const meta = join(tmp, 'chapters.txt')
writeFileSync(meta, ';FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=Начало\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=6000\ntitle=Порт\n')
const font = join(tmp, 'Demo.ttf')
writeFileSync(font, randomBytes(2048))
const cover = join(tmp, 'cover.png')
ffmpeg('-f', 'lavfi', '-i', 'color=red:s=120x180:d=1', '-frames:v', 1, cover)
/** Рисованная сценка: ровные пятна, резкие края, движение. `drop` — кадры, которых нет: частота становится переменной */
function video(file, { size, secs, drop = '', out = [], subs = 'srt', extras = false, rate = '24000/1001' }) {
  mkdirSync(dirname(file), { recursive: true })
  const [w, h] = size.split('x').map(Number)
  const scene = `color=0x3a6ea5:s=${size}:r=${rate}:d=${secs},drawbox=x=0:y=ih*2/3:w=iw:h=ih/3:color=0x2e5339:t=fill,drawbox=x=iw/8:y=ih/5:w=iw/5:h=ih/2:color=0xd9a441:t=fill,drawbox=x=iw/8:y=ih/5:w=iw/5:h=ih/2:color=black:t=4`
  ffmpeg('-f', 'lavfi', '-i', scene, '-f', 'lavfi', '-i', `color=0xc1443c:s=${w >> 3}x${h >> 3}:r=${rate}:d=${secs}`,
    '-f', 'lavfi', '-i', `sine=300:d=${secs}`, '-f', 'lavfi', '-i', `sine=600:d=${secs}`, '-i', srt, '-i', meta,
    '-filter_complex', `[0][1]overlay=x='W/2+W/4*sin(t)':y=H/3${drop && `,select='${drop}'`},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709[v]`,
    '-map', '[v]', '-map', 2, '-map', 3, '-map', 4, '-map_metadata', 5, '-map_chapters', 5, ...(extras ? ['-attach', font, '-metadata:s:t:0', 'mimetype=font/ttf', '-attach', cover, '-metadata:s:t:1', 'mimetype=image/png', '-metadata:s:t:1', 'filename=cover.png'] : []),
    '-fps_mode', 'passthrough', '-c:v', 'libx264', '-preset', 'veryfast', '-crf', 16, '-g', 48, '-c:a', 'aac', '-c:s', subs,
    '-metadata:s:a:0', 'language=rus', '-metadata:s:a:0', 'title=Северный', '-metadata:s:a:1', 'language=jpn', '-metadata:s:a:1', 'title=Original', '-metadata:s:s:0', 'language=rus', ...out, file)
}
const nfo = (kind, name) => `<${kind}><title>${name}</title><plot>Проверка.</plot><year>2021</year></${kind}>`
const [SHOW, FILM, LIVE] = ['Lantern', 'Harbour', 'Voyage'].map(n => `Demo ${n} ${tag}`)
const ep = n => join(folder, 'shows', SHOW, `${SHOW} S01E0${n}.${n === 2 ? 'mp4' : 'mkv'}`)
const film = name => join(folder, 'films', `${name} (2021)`, `${name} (2021).mkv`)
video(ep(1), { size: '640x360', secs: 6, drop: 'not(between(n,40,52))*gt(mod(n,7),0)', extras: true })
video(ep(2), { size: '640x360', secs: 4, subs: 'mov_text' })
video(film(FILM), { size: '1920x1080', secs: 34 })
video(film(LIVE), { size: '640x360', secs: 3 })
writeFileSync(join(folder, 'shows', SHOW, 'tvshow.nfo'), nfo('tvshow', SHOW))
for (const f of [FILM, LIVE]) writeFileSync(join(dirname(film(f)), 'movie.nfo'), nfo('movie', f))

const made = f => f.replace(/\.[^.]+$/, ' [Upscaled].mkv')
const hidden = f => readdirSync(dirname(f)).filter(n => n.startsWith('.dalycinema'))
const pts = f => probe(f, '-select_streams', 'V:0', '-show_entries', 'packet=pts_time').packets.map(p => Math.round(p.pts_time * 1000)).sort((a, b) => a - b)
const kinds = f => probe(f, '-show_streams').streams.map(s => s.codec_type).sort().join()
/** Кадр в RGB, сжатый до 64×36: так видно, не сдвинулся ли цвет */
const look = (f, at) => ffmpeg('-ss', at, '-i', f, '-frames:v', 1, '-vf', 'scale=64:36:flags=area,format=rgb24', '-f', 'rawvideo', '-')
const apart = (a, b) => { let max = 0, sum = 0; for (let i = 0; i < a.length; i++) { const d = Math.abs(a[i] - b[i]); max = Math.max(max, d); sum += d } return { max, mean: sum / a.length } }

let failed = false
try {
  const libs = {}
  for (const [name, kind, sub] of [['Фильмы', 'movies', 'films'], ['Сериалы', 'series', 'shows']]) {
    const l = await send('POST', '/api/admin/libraries', { name: `${name} ${tag}`, kind, path: join(folder, sub) })
    libs[kind] = l.id
    undo.unshift(async () => { await boss('DELETE', `/api/admin/libraries/${l.id}`) })
    await send('POST', `/api/admin/libraries/${l.id}/scan`)
  }
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE title LIKE :'t';`, { t: `%${tag}` }) })
  const find = name => until(async () => (await get(`/api/titles?q=${encodeURIComponent(name)}`)).items.find(t => t.title === name)?.id, 60_000, name)
  const [show, movie, live] = [await find(SHOW), await find(FILM), await find(LIVE)]
  const eps = await until(async () => { const e = await get(`/api/titles/${show}/episodes?season=1`); return e.length === 2 && e }, 20_000, 'серии')
  const ids = `{${[show, movie, live]}}`
  await until(() => sql(`SELECT count(*) FROM files WHERE title_id = ANY(:'t') AND analyzed_at IS NOT NULL;`, { t: ids }) === '4', 60_000, 'файлы подготовлены')
  sql(`UPDATE titles SET anime = true WHERE id = :'t';`, { t: show })
  sql(`UPDATE titles SET genres = '{Мультфильм}' WHERE id = :'t';`, { t: movie })

  const at = (titleId, more = {}) => `titleId=${titleId}${Object.entries(more).map(([k, v]) => `&${k}=${v}`).join('')}`
  const state = (id, more) => get(`/api/admin/upscale?${at(id, more)}`)
  const versions = (id, episode, as = boss) => get(`/api/titles/${id}/versions${episode ? `?episode=${episode}` : ''}`, as)

  // ─── Кому и что ───
  for (const [m, p, b] of [['GET', `/api/admin/upscale?${at(show)}`], ['POST', '/api/admin/upscale', { titleId: show, net: 'fine' }], ['DELETE', `/api/admin/upscale/ready?${at(show)}`], ['GET', '/api/admin/upscale/titles']]) {
    if ((await mira(m, p, b)).status !== 403) throw new Error(`${m} ${p}: зрителю открыто`)
  }
  need(true, 'просит, смотрит и удаляет только администратор')
  const no = await state(live)
  need(no.todo === 0 && /аниме/.test(no.reason), `живое кино не улучшаем: «${no.reason}»`)
  need((await boss('POST', '/api/admin/upscale', { titleId: live, net: 'fine' })).json?.error?.code === 'upscale_unfit', 'и по прямой просьбе тоже')
  need((await boss('POST', '/api/admin/upscale', { titleId: show, net: 'нет' })).status === 400, 'чужое имя сети — отказ')
  const s = await state(show)
  need(s.todo === 2 && !s.queued && !s.ready && (await state(show, { episodeId: eps[0].id })).todo === 1 && (await state(show, { season: 2 })).todo === 0, 'сериал — две серии, серия — одна, чужой сезон — ничего')

  // ─── Оценка ───
  const cost = await get(`/api/admin/upscale/estimate?${at(movie)}&net=fine`)
  need(cost.ms > 1000 && cost.sizeBytes > 100_000 && cost.freeBytes > 0 && cost.enough, `оценка по пробе: ${Math.round(cost.ms / 1000)} с, ${(cost.sizeBytes / 1e6).toFixed(1)} МБ`)

  // ─── Работа ───
  await send('POST', '/api/admin/upscale', { titleId: show, season: 1, net: 'fine' })
  await send('DELETE', `/api/admin/upscale?${at(show, { episodeId: eps[1].id })}`)
  need((await state(show)).queued === 1, 'одну серию сняли с очереди')
  await send('POST', '/api/admin/upscale', { titleId: show, net: 'fine' })
  const queue = await state(show)
  need(queue.queued === 2 && queue.todo === 0, 'две серии в очереди')
  await until(async () => (await state(show)).ready === 2, LONG, 'обе серии готовы')
  need(!hidden(ep(1)).length && existsSync(made(ep(1))) && existsSync(made(ep(2))), 'готовое лежит рядом с исходным, временного не осталось')
  const [a, b] = [pts(ep(1)), pts(made(ep(1)))]
  need(a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) <= 1), `переменная частота: все ${a.length} кадров на своих местах`)
  need(pts(ep(2)).length === pts(made(ep(2))).length && pts(ep(2)).every((v, i) => Math.abs(v - pts(made(ep(2)))[i]) <= 1), 'MP4: кадры на своих местах')
  need(kinds(ep(1)) === kinds(made(ep(1))) && kinds(ep(1)) === 'attachment,audio,audio,subtitle,video,video', `дорожки, шрифт и обложка на месте: ${kinds(made(ep(1)))}`)
  need(kinds(made(ep(2))) === 'audio,audio,subtitle,video', 'субтитры MP4 переехали')
  const v = probe(made(ep(1)), '-show_streams').streams[0]
  need(v.width === 1280 && v.height === 720 && v.codec_name === 'hevc' && v.pix_fmt === 'yuv420p10le' && v.color_space === 'bt709' && v.color_range === 'tv' && v.color_transfer === 'bt709', `вдвое больше, HEVC 10 бит, пометки цвета прежние: ${[v.width, v.height, v.codec_name, v.pix_fmt, v.color_space, v.color_transfer, v.color_primaries, v.color_range].join(' ')}`)
  const ch = probe(made(ep(1)), '-show_chapters').chapters
  need(ch.length === 2 && ch[1].tags.title === 'Порт', 'главы на месте')
  const [d1, d2] = [ep(1), made(ep(1))].map(f => Number(probe(f, '-show_format').format.duration))
  need(Math.abs(d1 - d2) < 0.05, `длительность: ${d1} и ${d2}`)
  for (const t of [0.5, 3.5]) {
    const d = apart(look(ep(1), t), look(made(ep(1)), t))
    need(d.mean < 1.5 && d.max < 24, `цвет не сдвинулся: в среднем ${d.mean.toFixed(2)}, больше всего ${d.max}`)
  }
  ffmpeg('-xerror', '-i', made(ep(1)), '-map', 0, '-map', '-0:t', '-c:s', 'copy', '-f', 'null', '-')
  need(true, 'играется до конца без ошибок')

  // ─── Как её видят ───
  const all = (await versions(show, eps[0].id)).versions
  const [own, big] = [all.find(x => x.height === 360), all.find(x => x.height === 720)]
  need(all.length === 2 && big.label === '720p · улучшено' && big.path === made(ep(1)), `две версии: ${all.map(x => x.label).join(', ')}`)
  const names = x => x.audio.map(t => [t.lang, t.title, t.studio, t.dubType].join()).join(' | ')
  need(names(own) === names(big) && big.subtitles[0].lang === 'ru' && big.audio.length === 2, `озвучки названы так же: ${names(big)}`)
  need((await get(`/api/titles/${show}`)).height === 360, 'карточка не выдаёт сериал за более чёткий')
  const caps = { platform: 'tvos', video: ['h264', 'hevc'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: false }
  const play = async (c, more = {}) => {
    const r = await send('POST', '/api/playback', { titleId: show, episodeId: eps[0].id, caps: { ...caps, ...c }, ...more }, mira)
    await send('DELETE', `/api/playback/${r.id}`, undefined, mira)
    return r
  }
  const tv = await play({})
  need(tv.version.id === big.id && tv.decision.video !== 'transcode', 'устройству с 4K она включается сама и без перекодирования')
  need((await play({ maxHeight: null })).version.id === own.id && (await play({ maxHeight: 480 })).version.id === own.id && (await play({ video: ['h264'] })).version.id === own.id, 'остальным — исходная')
  need((await play({ maxHeight: null }, { versionId: big.id })).version.id === big.id && (await play({ maxHeight: null })).version.id === big.id, 'выбрали руками — выбор помнится')
  await send('PUT', `/api/versions/${big.id}/markers`, { markers: [{ type: 'opening', startMs: 1000, endMs: 3000 }] })
  need((await play({}, { versionId: own.id })).markers.length === 1 && (await play({}, { versionId: big.id })).markers.length === 1, 'отметки у двух версий общие')

  // ─── Обход и потеря базы ───
  const count = () => sql(`SELECT count(*), count(upscaled), count(made_from) FROM files WHERE title_id = :'t' AND NOT missing;`, { t: show })
  const scan = async () => {
    const was = sql(`SELECT last_scan_at FROM libraries WHERE id = :'l';`, { l: libs.series })
    await send('POST', `/api/admin/libraries/${libs.series}/scan`)
    await until(() => sql(`SELECT last_scan_at FROM libraries WHERE id = :'l';`, { l: libs.series }) !== was, 60_000, 'обход')
  }
  await scan()
  need(count() === '4|2|2', 'обход ничего не задвоил')
  sql(`DELETE FROM files WHERE upscaled IS NOT NULL AND title_id = :'t';`, { t: show })
  need((await state(show)).todo === 2, 'записи пропали')
  await scan()
  need(count() === '4|2|2' && (await versions(show, eps[0].id)).versions.some(x => x.label === '720p · улучшено'), 'обход узнал готовое по пометке в файле и связал с исходным')

  // ─── Пауза, отмена ───
  await send('POST', '/api/admin/upscale', { titleId: movie, net: 'fine' })
  const job = async () => (await get('/api/admin/jobs')).running.find(j => j.kind === 'upscale')
  await until(async () => (await job())?.progress > 0, LONG, 'фильм пошёл')
  const seat = await send('POST', '/api/playback', { titleId: show, episodeId: eps[1].id, caps }, mira)
  await until(async () => (await job())?.waiting, 20_000, 'пауза')
  const before = (await job()).progress
  await sleep(4000)
  need((await job()).progress === before, 'пока смотрят, работа стоит')
  await send('DELETE', `/api/playback/${seat.id}`, undefined, mira)
  await until(async () => { const j = await job(); return j && !j.waiting && j.progress > before }, 60_000, 'пошла дальше')
  need(hidden(film(FILM)).length === 1, 'зритель ушёл — пошла дальше')
  const list = await get('/api/admin/upscale/titles')
  need(list.find(x => x.titleId === movie)?.queued === 1 && list.find(x => x.titleId === show)?.ready === 2, 'список: у фильма работа, у сериала готовое')
  await send('DELETE', `/api/admin/jobs/${(await job()).id}`)
  await until(() => !hidden(film(FILM)).length, 20_000, 'папка убрана')
  need((await state(movie)).todo === 1 && !(await job()) && !existsSync(made(film(FILM))), 'отмена не оставляет ничего')

  // ─── Настоящий 4K, два куска ───
  const began = Date.now()
  await send('POST', '/api/admin/upscale', { titleId: movie, net: 'fine-clean' })
  await until(async () => (await state(movie)).ready === 1, LONG * 2, 'фильм готов')
  const [f, g] = [pts(film(FILM)), pts(made(film(FILM)))]
  need(f.length === g.length && f.every((x, i) => Math.abs(x - g[i]) <= 1), `1080p → 4K, ${f.length} кадров за ${Math.round((Date.now() - began) / 1000)} с: стык кусков не виден по времени`)
  const top = probe(made(film(FILM)), '-show_streams').streams[0]
  need(top.width === 3840 && top.height === 2160 && (await versions(movie)).versions.some(x => x.label === '2160p · улучшено'), '«2160p · улучшено»')
  const seam = apart(look(film(FILM), 30), look(made(film(FILM)), 30))
  need(seam.mean < 1.5, `и по картинке: ${seam.mean.toFixed(2)}`)

  // ─── Перезапуск ───
  if (process.argv[3]) {
    await send('DELETE', `/api/admin/upscale/ready?${at(movie)}`)
    await send('POST', '/api/admin/upscale', { titleId: movie, net: 'fine' })
    const pieces = () => hidden(film(FILM)).flatMap(d => readdirSync(join(dirname(film(FILM)), d))).filter(n => /^\d+_\d+_\d+\.mkv$/.test(n))
    await until(() => pieces().length === 1, LONG, 'первый кусок')
    const [piece] = pieces()
    const inode = () => statSync(join(dirname(film(FILM)), hidden(film(FILM))[0], piece)).ino
    const was = inode()
    execFileSync('kill', ['-9', execFileSync('lsof', ['-ti', `tcp:${new URL(base).port}`, '-sTCP:LISTEN']).toString().trim()])
    await sleep(3000)
    const orphans = () => { try { return execFileSync('pgrep', ['-f', `upscale .*${tag}`]).toString().trim() } catch { return '' } }
    need(!orphans(), 'сервер убили — процесс сети не остался')
    const again = spawn(process.argv[3], { stdio: 'ignore', env: { ...process.env, ...env } })
    undo.push(async () => { again.kill('SIGTERM') })
    await until(() => fetch(`${base}/api/health`).then(x => x.ok, () => false), 30_000, 'сервер поднялся')
    await until(async () => (await job())?.progress > 0.8, LONG, 'продолжил')
    need(inode() === was, 'после перезапуска готовый кусок не переделывают')
    await until(async () => (await state(movie)).ready === 1, LONG, 'фильм готов')
    const h = pts(made(film(FILM)))
    need(f.length === h.length && f.every((x, i) => Math.abs(x - h[i]) <= 1), 'и кадры снова все на местах')
  }

  // ─── Удаление ───
  const mark = statSync(ep(2)).size
  const left = await send('DELETE', `/api/admin/upscale/ready?${at(show, { episodeId: eps[1].id })}`)
  need(left.ready === 0 && left.todo === 1 && !existsSync(made(ep(2))) && statSync(ep(2)).size === mark, 'удалили готовое — исходное на месте')
  const main = (await versions(show, eps[0].id)).versions.find(x => x.height === 360)
  await send('PUT', `/api/versions/${main.id}/markers`, { markers: [{ type: 'opening', startMs: 1000, endMs: 3000 }] })
  await send('DELETE', `/api/admin/files/${main.id}`)
  const last = await play({ video: ['h264'] })
  need(!existsSync(ep(1)) && existsSync(made(ep(1))) && last.version.height === 720 && last.markers.length === 1, 'исходное удалили — готовое осталось единственным, отметки при нём')
  const log = sql(`SELECT string_agg(DISTINCT kind, ',' ORDER BY kind) FROM audit WHERE user_id = :'u' AND kind LIKE 'upscale%';`, { u: boss.id })
  need(log === 'upscale.remove,upscale.start,upscale.stop', 'всё записано в журнал действий')
  console.log('Готово')
}
catch (e) { failed = true; console.error('✗', e.message) }
finally { for (const f of undo) await f().catch(e => console.error('уборка:', e.message)) }
process.exit(failed ? 1 : 0)
