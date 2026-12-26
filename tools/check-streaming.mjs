#!/usr/bin/env node
// Просмотр из раздачи на живом сервере, без интернета: три серии с двумя озвучками внутри, третьей отдельными
// файлами и субтитрами. Раздающий медленный, поэтому видно, что скачивается только то, что смотрят.
//   node tools/check-streaming.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed, sleep, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const LEN = 300
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const stamp = s => `0:${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}.00`
const lines = Array.from({ length: LEN / 5 }, (_, i) => i * 5)
writeFileSync(join(tmp, 'subs.ass'), `[Script Info]\nScriptType: v4.00+\nPlayResX: 1280\nPlayResY: 720\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,30,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n${lines.map(s => `Dialogue: 0,${stamp(s)},${stamp(s + 4)},Default,,0,0,0,,Реплика на ${s}-й секунде`).join('\n')}\n`)
const folder = 'Demo Lantern (2024) WEB-DL 720p'
mkdirSync(join(tmp, 'Rus Sound'))
const ff = args => execFileSync('ffmpeg', ['-v', 'error', '-y', ...args])
const episodes = [1, 2, 3].map(n => `Demo Lantern - S01E0${n}`)
ff(['-f', 'lavfi', '-i', `testsrc2=s=1280x720:r=24:d=${LEN}`, '-f', 'lavfi', '-i', `sine=440:d=${LEN}`, '-f', 'lavfi', '-i', `sine=880:d=${LEN}`, '-i', join(tmp, 'subs.ass'),
  '-map', '0', '-map', '1', '-map', '2', '-map', '3', '-c:v', 'libx264', '-preset', 'ultrafast', '-b:v', '1500k', '-g', '96', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-c:s', 'ass',
  '-metadata:s:a:0', 'language=jpn', '-metadata:s:a:1', 'language=rus', '-metadata:s:a:1', 'title=AniLibria', '-metadata:s:s:0', 'language=rus', '-metadata:s:s:0', 'title=Полные', join(tmp, `${episodes[0]}.mkv`)])
ff(['-f', 'lavfi', '-i', `sine=220:d=${LEN}`, '-c:a', 'aac', '-metadata:s:a:0', 'language=rus', join(tmp, 'Rus Sound', `${episodes[0]}.mka`)])
const [video, sound] = [readFileSync(join(tmp, `${episodes[0]}.mkv`)), readFileSync(join(tmp, 'Rus Sound', `${episodes[0]}.mka`))]
// Серии отличаются байтом в хвосте: одинаковые куски клиент мог бы узнать
const own = (b, n) => Buffer.concat([b, Buffer.from([0xec, 0x81, n])])
const lab = await seed(folder, [
  ...episodes.map((e, n) => ({ path: `Rus Sound/${e}.mka`, data: own(sound, n) })),
  ...episodes.map((e, n) => ({ path: `${e}.mkv`, data: own(video, n) })),
], { bps: 4 << 20 })

const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
let api, d, library
let failed = false
const took = async (what, f) => { const t = Date.now(); const r = await f(); console.log(`  ${what}: ${((Date.now() - t) / 1000).toFixed(1)} с`); return r }
const get = async p => { const r = await fetch(base + p); if (!r.ok) throw new Error(`${p}: ${r.status} ${await r.text()}`); return Buffer.from(await r.arrayBuffer()) }
const text = async p => (await get(p)).toString()
const uris = t => t.split('\n').filter(l => l && !l.startsWith('#'))
try {
  api = await client(base)
  const source = lab.torrent().toString('base64')
  library = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'series')
  d = (await api('POST', '/api/downloads', { source, keep: false })).json
  need(d.state === 'watch' && !d.keep, 'раздача открыта для просмотра, а не скачивается')
  need(d.libraryId && d.titleId, 'медиатека и тайтл определены сами')
  const eps = (await api('GET', `/api/titles/${d.titleId}/episodes?season=1`)).json
  need(eps.length === 3, 'все три серии сразу в каталоге')
  const s = await took('первый запуск', async () => (await api('POST', '/api/playback', { titleId: d.titleId, episodeId: eps[0].id, caps })).json)
  need(s.streaming && s.version.streaming && s.mode === 'hls', 'сеанс идёт из раздачи')
  need(s.decision.video === 'copy', `видео без перекодирования (${s.decision.reason ?? ''})`)
  need(s.version.audio.length === 3 && s.version.audio.some(a => a.studio === 'AniLibria') && s.version.audio.some(a => a.external), 'озвучки: оригинал, студия и отдельный файл')
  const rus = s.version.audio.find(a => a.external)
  const hls = `/api/playback/${s.id}/hls/`
  const master = await text(hls + 'master.m3u8')
  const list = uris(master)[0]
  const parts = uris(await text(hls + list))
  const dir = hls + list.replace(/[^/]+$/, '')
  const seg = i => took(`сегмент ${i} из ${parts.length}`, () => get(dir + parts[i]))
  need((await seg(0)).length > 1000, 'начало играет')
  need((await seg(Math.floor(parts.length * 0.7))).length > 1000, 'перемотка в середину играет')
  const torrent = async () => (await api('GET', `/api/playback/${s.id}/torrent`)).json
  let t = await torrent()
  // Раздающий называется новым именем на каждое соединение, их бывает два
  need(t.peers >= 1 && !t.complete && t.doneBytes < t.sizeBytes * 0.7, `скачано только нужное: ${Math.round(t.doneBytes / t.sizeBytes * 100)} % файла`)
  // ─── Кадры для перемотки: раздача ещё качается ───
  const sb = s.storyboard
  need(sb && sb.columns * sb.rows === 1 && sb.count === LEN * 1000 / sb.intervalMs + 1 && sb.width === 320 && sb.height === 180, 'предпросмотр есть с первой секунды')
  const frame = async (n, id = s.id) => { const r = await fetch(base + sb.url.replace(s.id, id).replace('{n}', n)); return { ok: r.ok, status: r.status, type: r.headers.get('content-type'), data: Buffer.from(await r.arrayBuffer()) } }
  const far = Math.floor(sb.count * 0.9)
  const shot = await took('кадр из места, которого ещё нет', () => frame(far))
  need(shot.ok && shot.type === 'image/jpeg' && shot.data.length > 1000, 'кадр пришёл, а его кусок скачан вне очереди')
  t = await torrent()
  need(!t.complete, `весь файл для этого не нужен: ${Math.round(t.doneBytes / t.sizeBytes * 100)} %`)
  need((await took('он же второй раз', () => frame(far))).data.equals(shot.data), 'готовый кадр отдаётся сразу')
  need(!(await frame(1)).data.equals(shot.data), 'в другом месте кадр другой')
  need((await frame(sb.count + 5)).status === 404 && (await frame('..%2f..%2fx')).status === 404, 'лишнего не отдаёт')
  const sub = s.subtitles.find(x => x.format === 'ass')
  need(sub?.partMs === 20_000, 'субтитры отдаются кусками')
  const part = await took('кусок субтитров', () => text(`${sub.assUrl}?part=9`))
  need(part.includes('0:03:05.00') && part.includes('Реплика на 185-й секунде') && !part.includes('Реплика на 205-й'), 'время в куске — от начала файла')
  need((await text(`${sub.vttUrl}?part=9`)).includes('03:05.000'), 'и в WebVTT тоже')
  const all = (await api('POST', '/api/playback', { titleId: d.titleId, episodeId: eps[0].id, audioTrackId: rus.id, caps })).json
  const m2 = await text(`/api/playback/${all.id}/hls/master.m3u8`)
  const audio = m2.split('\n').find(l => l.includes('TYPE=AUDIO') && l.includes(rus.id)).match(/URI="([^"]+)"/)[1]
  const audioParts = uris(await text(`/api/playback/${all.id}/hls/${audio}`))
  need((await get(`/api/playback/${all.id}/hls/${audio.replace(/[^/]+$/, '')}${audioParts[10]}`)).length > 1000, 'озвучка из отдельного файла раздачи играет')
  await api('POST', `/api/playback/${all.id}/progress`, { positionMs: 100_000, state: 'playing' })
  await until(async () => (await api('GET', `/api/playback/${all.id}/torrent`)).json.complete, 60_000, 'серия докачалась за время просмотра')
  need((await api('GET', '/api/downloads')).json.find(x => x.id === d.id).files.filter(f => f.path.includes('E03')).every(f => f.doneBytes < f.sizeBytes / 2), 'остальные серии не качаются')
  await api('DELETE', `/api/playback/${all.id}`)

  // Понравилось — скачать целиком
  const before = lab.sent.bytes
  await api('POST', `/api/downloads/${d.id}/keep`)
  await until(async () => { const x = (await api('GET', '/api/downloads')).json.find(x => x.id === d.id); if (x.state === 'error') throw new Error(x.error); return x.state === 'done' }, 120_000, 'раздача скачалась')
  need(lab.sent.bytes - before < lab.size * 0.9, 'просмотренное второй раз не качалось')
  need(existsSync(join(library.path, folder, `${episodes[2]}.mkv`)), 'файлы лежат в медиатеке')
  await sleep(3000)
  const after = (await api('GET', `/api/titles/${d.titleId}/episodes?season=1`)).json
  need(after.length === 3 && after[0].id === eps[0].id && after[0].positionMs === 100_000, 'место остановки сохранилось')
  const v = (await api('POST', '/api/playback', { titleId: d.titleId, episodeId: eps[0].id, caps })).json
  need(!v.streaming && v.version.id === s.version.id && v.versions.length === 1 && v.version.audio.length === 3, 'это та же версия, теперь с диска')
  await api('DELETE', `/api/playback/${v.id}`)
} catch (e) { failed = true; console.error('✗', e.message) }
if (d) await api('DELETE', `/api/downloads/${d.id}`).catch(e => console.error(e.message))
if (library && existsSync(join(library.path, folder))) {
  rmSync(join(library.path, folder), { recursive: true })
  await api('POST', `/api/admin/libraries/${library.id}/scan`)
}
rmSync(tmp, { recursive: true })
lab.close()
process.exit(failed ? 1 : 0)
