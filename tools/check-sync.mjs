#!/usr/bin/env node
// Настройки общие для всех устройств: телевизор и телефон одного человека, на телефоне меняют — телевизор узнаёт сразу.
//   node tools/check-sync.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed, sleep, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const admin = await client(base)
const post = async (path, body) => (await fetch(base + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) })).json()
/** Устройство входит по коду, как телевизор */
async function device(name, platform) {
  const d = await post('/api/auth/device/start', { name, platform })
  await admin('POST', `/api/auth/device/${d.userCode}/approve`)
  const { token } = await post('/api/auth/device/poll', { deviceCode: d.deviceCode })
  const headers = { 'authorization': `Bearer ${token}`, 'content-type': 'application/json' }
  const api = async (method, path, body) => {
    const r = await fetch(base + path, { method, headers, body: body && JSON.stringify(body) })
    const text = await r.text()
    return { status: r.status, json: text ? JSON.parse(text) : null }
  }
  const heard = []
  const ws = new WebSocket(`${base.replace('http', 'ws')}/api/me/changes`, { headers })
  ws.onmessage = m => heard.push(JSON.parse(m.data))
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error('не подключился')) })
  return { api, heard, ws, id: (await api('GET', '/api/me/devices')).json.find(x => x.current).id }
}

const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
let failed = false
let lab, tv, phone, kept, download
try {
  [tv, phone] = [await device('Проверка: телевизор', 'tvos'), await device('Проверка: телефон', 'ios')]
  const me = async d => (await d.api('GET', '/api/me')).json
  kept = (await me(tv)).settings
  const change = async (from, to, patch) => {
    to.heard.length = 0
    const at = performance.now()
    const r = await from.api('PATCH', '/api/me/settings', patch)
    if (r.status !== 200) return { status: r.status }
    while (!to.heard.length && performance.now() - at < 5000) await sleep(5)
    return { status: 200, ms: Math.round(performance.now() - at), settings: to.heard.find(m => m.type === 'settings')?.settings }
  }
  const flip = kept.skip.opening === 'auto' ? 'ask' : 'auto'
  let x = await change(phone, tv, { skip: { opening: flip } })
  need(x.settings?.skip.opening === flip && x.settings.skip.ending === kept.skip.ending, `пропуск опенинга: телевизор узнал через ${x.ms} мс, остальное на месте`)
  x = await change(tv, phone, { upscale: { mode: 'fine' } })
  need(x.settings?.upscale.mode === 'fine' && x.settings.upscale.clean === kept.upscale.clean, 'улучшение картинки — с телевизора на телефон')
  x = await change(phone, tv, { player: { rememberSpeed: true, speed: 1.25 }, together: { stickers: false } })
  need(x.settings?.player.speed === 1.25 && x.settings.together.stickers === false && x.settings.together.chatOver, 'скорость и стикеры — тоже')
  for (const [patch, what] of [[{ upscale: { mode: 'ультра' } }, 'режима'], [{ player: { speed: 40 } }, 'скорости']]) need((await change(phone, tv, patch)).status === 400, `негодное значение ${what} отвергнуто`)
  need(!tv.heard.length, 'об отказе другим не говорим')

  // Сорок перемен вперемешку с двух устройств: ни одна не затёрла другую
  await Promise.all(Array.from({ length: 20 }, (_, i) => [phone.api('PATCH', '/api/me/settings', { player: { skipBackMs: 5000 + i } }), tv.api('PATCH', '/api/me/settings', { player: { skipForwardMs: 6000 + i } })]).flat())
  await phone.api('PATCH', '/api/me/settings', { dates: 'ymd' })
  const now = (await me(tv)).settings
  need(now.dates === 'ymd' && now.player.skipBackMs >= 5000 && now.player.skipBackMs < 5020 && now.player.skipForwardMs >= 6000 && now.player.skipForwardMs < 6020 && now.player.speed === 1.25, 'два устройства в одну секунду друг друга не затирают')
  const players = (await admin('GET', '/api/devices/players')).json
  need(!players.some(d => d.id === tv.id || d.id === phone.id), 'в списке «Играть на…» приложений нет')
  need((await fetch(`${base}/api/me/changes`)).status === 401, 'без входа не слушают')

  // Озвучка: выбрали на телефоне — на телевизоре играет она
  const file = join(tmp, 'a.mkv')
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1600x900:r=24:d=20', '-f', 'lavfi', '-i', 'sine=300:d=20', '-f', 'lavfi', '-i', 'sine=500:d=20', '-map', '0', '-map', '1', '-map', '2', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac',
    '-metadata:s:a:0', 'language=rus', '-metadata:s:a:0', 'title=Северный', '-metadata:s:a:1', 'language=rus', '-metadata:s:a:1', 'title=TV8', '-disposition:a:0', 'default', file])
  lab = await seed('Quiet Harbor (2018) S01 BDRip 720p', [1, 2].map(n => ({ path: `Quiet.Harbor.S01E0${n}.720p.BDRip.mkv`, data: Buffer.concat([readFileSync(file), Buffer.from([0xec, 0x81, n])]) })))
  download = (await admin('POST', '/api/downloads', { source: lab.torrent().toString('base64'), keep: false })).json
  const titleId = download.titleId
  const [{ id: episodeId }] = (await admin('GET', `/api/titles/${titleId}/episodes?season=1`)).json
  const caps = { platform: 'tvos', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
  const play = async (d) => {
    const s = (await d.api('POST', '/api/playback', { titleId, episodeId, caps })).json
    await d.api('DELETE', `/api/playback/${s.id}`)
    return s.version.audio.find(a => a.id === s.selection.audioTrackId)
  }
  const first = await play(tv)
  const other = first.title === 'TV8' ? 'Северный' : 'TV8'
  tv.heard.length = 0
  await phone.api('PUT', `/api/titles/${titleId}/prefs`, { audioLang: 'ru', audioStudioId: null, dubType: 'unknown', audioName: other, audioIndex: other === 'TV8' ? 1 : 0 })
  await until(() => tv.heard.some(m => m.type === 'title' && m.titleId === titleId), 5000, 'телевизор узнал о новой озвучке')
  need((await play(tv)).title === other, `озвучку «${other}» выбрали на телефоне — на телевизоре играет она`)

  await admin('DELETE', `/api/me/devices/${phone.id}`)
  await until(() => phone.heard.some(m => m.type === 'access'), 40_000, 'отозванный вход узнал об этом')
  need(true, 'вход отозвали — приложение узнало сразу')
} catch (e) { failed = true; console.error('✗', e.message) }
if (kept) await admin('PATCH', '/api/me/settings', kept).catch(e => console.error(e.message))
if (download) await admin('DELETE', `/api/downloads/${download.id}`).catch(e => console.error(e.message))
for (const d of [tv, phone]) if (d) { d.ws.close(); await admin('DELETE', `/api/me/devices/${d.id}`).catch(() => {}) }
rmSync(tmp, { recursive: true })
lab?.close()
process.exit(failed ? 1 : 0)
