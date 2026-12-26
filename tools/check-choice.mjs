#!/usr/bin/env node
// Играет то, что выбрали: у сериала две раздачи разной чёткости, в каждой — две русские озвучки неизвестных студий.
// Проверяет, что выбранные раздача и озвучка переходят на другие серии, а подпись качества честная.
//   node tools/check-choice.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
/** Раздача из двух серий; `dubs` — подписи русских дорожек, первая — по умолчанию */
async function release(name, size, tag, dubs) {
  const file = join(tmp, `${tag}.mkv`)
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `testsrc2=s=${size}:r=24:d=20`, ...[0, 1, 2].flatMap(i => ['-f', 'lavfi', '-i', `sine=${220 * (i + 1)}:d=20`]),
    '-map', '0', '-map', '1', '-map', '2', '-map', '3', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac',
    '-metadata:s:a:0', 'language=eng', ...dubs.flatMap((d, i) => [`-metadata:s:a:${i + 1}`, 'language=rus', `-metadata:s:a:${i + 1}`, `title=${d}`]), '-disposition:a:0', '0', '-disposition:a:1', 'default', file])
  const data = readFileSync(file)
  return seed(name, [1, 2].map(n => ({ path: `Quiet.Beacon.S01E0${n}.${tag}.mkv`, data: Buffer.concat([data, Buffer.from([0xec, 0x81, n])]) })))
}
const [big, small] = await Promise.all([
  release('Quiet Beacon (2019) S01 BDRip 900p', '1600x900', '900p.BDRip', ['Северный', 'TV8']),
  release('Quiet Beacon (2019) S01 BDRip 720p', '1280x720', '720p.BDRip', ['Stereo 2.0 @ 192 kbps |Северный|', 'Stereo 2.0 @ 192 kbps |ТВ8|']),
])
const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
let api
let failed = false
const opened = []
try {
  api = await client(base)
  const take = async (lab, titleId) => {
    const d = (await api('POST', '/api/downloads', { source: lab.torrent().toString('base64'), keep: false, ...(titleId && { titleId, season: 1, episode: 1 }) })).json
    opened.push(d.id)
    return d
  }
  const first = await take(big)
  const titleId = first.titleId
  const eps = (await api('GET', `/api/titles/${titleId}/episodes?season=1`)).json
  const play = async (n, more = {}) => {
    const s = (await api('POST', '/api/playback', { titleId, episodeId: eps[n - 1].id, caps, ...more })).json
    await api('DELETE', `/api/playback/${s.id}`)
    return { ...s, dub: s.version.audio.find(a => a.id === s.selection.audioTrackId) }
  }
  let s = await play(1)
  need(s.version.label === '900p BluRay' || s.version.label.startsWith('900p'), `кадр 1600×900 подписан честно: ${s.version.label}`)
  need(s.dub.title === 'Северный' && !s.audioKept, 'пока не выбирали — озвучка по умолчанию')

  const second = await take(small, titleId)
  s = await play(1)
  need(s.version.release === second.id && s.version.height === 720, 'выбрали раздачу 720p — играет она, а не 900p')
  need(s.versions.length === 2, 'прежняя осталась среди версий')
  s = await play(2)
  need(s.version.release === second.id, 'следующая серия — из неё же')
  s = await play(2, { releaseId: first.id })
  need(s.version.release === first.id, 'releaseId включает названную раздачу')
  s = await play(1)
  need(s.version.release === first.id, 'и она становится выбранной')
  s = await play(1, { versionId: s.versions.find(v => v.release === second.id).id })
  need((await play(2)).version.release === second.id, 'смена версии в плеере тоже переходит на другие серии')

  // Озвучка: у обеих русских студия не узнана, различает их только подпись
  const eight = s.version.audio.find(a => a.title?.includes('ТВ8'))
  await play(1, { audioTrackId: eight.id })
  s = await play(2)
  need(s.dub.title?.includes('ТВ8') && s.audioKept, 'выбранная озвучка — основная и в следующей серии')
  s = await play(2, { releaseId: first.id })
  need(s.dub.title === 'TV8' && s.audioKept, 'и в другой раздаче, где она подписана иначе')
  const north = s.version.audio.findIndex(a => a.title === 'Северный')
  const a = s.version.audio[north]
  const prefs = (await api('PUT', `/api/titles/${titleId}/prefs`, { audioLang: a.lang, audioStudioId: null, dubType: a.dubType, audioName: a.title, audioIndex: north })).json
  need(prefs.audioName === 'Северный' && prefs.release === first.id, 'кнопка «Сделать основной» записывает озвучку и не трогает раздачу')
  s = await play(1)
  need(s.dub.title === 'Северный' && s.audioKept, 'после неё играет она')
  // Приложение постарше подписи не знает
  const old = (await api('PUT', `/api/titles/${titleId}/prefs`, { audioLang: 'ru', audioStudioId: null, dubType: 'unknown', versionHeight: 720 })).json
  need(old.audioName == null && old.audioIndex == null && old.release == null, 'выбор из старого приложения не смешивается с прежним')
  need((await play(1)).version.height === 720, 'и высота в нём работает по-прежнему')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const id of opened) await api('DELETE', `/api/downloads/${id}`).catch(e => console.error(e.message))
rmSync(tmp, { recursive: true })
for (const x of [big, small]) x.close()
process.exit(failed ? 1 : 0)
