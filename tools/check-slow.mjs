#!/usr/bin/env node
// Медленная раздача с большими кусками на живом сервере: открывают четвёртую серию — качается она, а не первая;
// начало не пришло за один запрос — следующий продолжает. Заодно поиск: источник, который не успел с одним вопросом,
// и раздача «1–5», найденная ради второй серии, которая годится и для третьей.
//   node tools/check-slow.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed, sleep } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const file = join(tmp, 'video.mkv')
execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=24:d=60,noise=alls=80:allf=t', '-f', 'lavfi', '-i', 'sine=440:d=60', '-c:v', 'libx264', '-preset', 'ultrafast',
  '-b:v', '3M', '-maxrate', '3M', '-bufsize', '3M', '-g', '96', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-metadata:s:a:0', 'language=jpn', file])
const video = readFileSync(file)
const lab = await seed('Slow Lantern (2024) WEB-DL 720p', [1, 2, 3, 4, 5].map(n => ({ path: `Slow Lantern - S01E0${n}.mkv`, data: Buffer.concat([video, Buffer.from([0xec, 0x81, n])]) })), { piece: 4 << 20, bps: 170_000 })

// Источник знает раздачу всего сезона, но отдаёт её только на «S01», а на вопрос про вторую серию молчит
const asked = []
const web = http.createServer(async (q, r) => {
  const words = new URL(q.url, 'http://x').searchParams.get('q') ?? ''
  asked.push(words)
  if (words.includes('S01E02')) await sleep(20_000)
  const item = words.endsWith('S01') && !asked.some(a => a.includes('S01E03')) ? '<item><title>Slow Lantern S01E01-E05 1080p WEB-DL H.264</title><size>5000000000</size><enclosure url="http://127.0.0.1:1/x.torrent" length="5000000000" type="application/x-bittorrent"/></item>' : ''
  r.setHeader('content-type', 'application/xml')
  r.end(`<rss version="2.0"><channel>${item}</channel></rss>`)
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))

const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
let api, d, source, s
let failed = false
const step = async (what, f) => { try { await f() } catch (e) { failed = true; console.error('✗', `${what}: ${e.message}`) } }
try {
  api = await client(base)
  d = (await api('POST', '/api/downloads', { source: lab.torrent().toString('base64'), keep: false, season: 1, episode: 4 })).json
  const eps = (await api('GET', `/api/titles/${d.titleId}/episodes?season=1`)).json
  need(eps.length === 5, 'все пять серий сразу в каталоге')
  const watch = async () => {
    const from = Date.now()
    let slow = 0
    for (; !s && Date.now() - from < 150_000;) {
      await api('POST', '/api/playback', { titleId: d.titleId, episodeId: eps[3].id, caps }).then((r) => { s = r.json }, (e) => {
        if (!e.message.includes('torrent_slow')) throw e
        slow++
      })
    }
    const took = Math.round((Date.now() - from) / 1000)
    need(s, `серия открылась за ${took} с, запросов: ${slow + 1}`)
    need(slow > 0 && took < 90, 'первый запрос не дождался, а следующий продолжил с того же места')
    const files = (await api('GET', '/api/downloads')).json.find(x => x.id === d.id).files
    const got = n => files.find(f => f.path.includes(`E0${n}`)).doneBytes
    // Крайние куски общие с соседними сериями: больше одного чужого куска с каждой стороны не приходит
    need(got(4) > 1e6 && got(1) + got(2) === 0 && got(3) < 4 << 20 && got(5) < 4 << 20, `качалась выбранная серия: ${[1, 2, 3, 4, 5].map(n => (got(n) / 1e6).toFixed(1)).join(' / ')} МБ`)
  }
  const status = async () => {
    await sleep(8000)
    const t = (await api('GET', `/api/titles/${d.titleId}/torrent?episode=${eps[3].id}`)).json
    need(t.peers >= 1 && t.sizeBytes > 1e7 && !t.complete, 'ход раздачи виден, пока серия ещё открывается')
  }
  const find = async () => {
    source = (await api('POST', '/api/admin/indexers', { name: 'Неспешный', kind: 'torznab', url: `http://127.0.0.1:${web.address().port}/api`, apiKey: 'k' })).json
    const releases = async n => (await api('GET', `/api/titles/${d.titleId}/releases?season=1${n ? `&episode=${n}` : ""}`)).json.items
    need((await releases(2)).length === 1, 'источник ответил с опозданием, но раздача нашлась')
    const next = await releases(3)
    need(next.length === 1 && next[0].episodes.from === 1 && next[0].episodes.to === 5, 'раздача «1–5» видна и у соседней серии')
    need((await releases(null)).length === 1, 'и у всего сезона')
  }
  await Promise.all([step('просмотр', watch), step('ход', status), step('поиск', find)])
} catch (e) { failed = true; console.error('✗', e.message) }
if (s) await api('DELETE', `/api/playback/${s.id}`).catch(() => {})
if (source) await api('DELETE', `/api/admin/indexers/${source.id}`).catch(e => console.error(e.message))
if (d) await api('DELETE', `/api/downloads/${d.id}`).catch(e => console.error(e.message))
rmSync(tmp, { recursive: true })
lab.close(); web.close(); web.closeAllConnections()
process.exit(failed ? 1 : 0)
