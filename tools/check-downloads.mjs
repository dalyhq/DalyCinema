#!/usr/bin/env node
// Загрузки от поиска до каталога на живом сервере, без интернета: свой источник Torznab, свой трекер
// и свой раздающий на 127.0.0.1, раздача — двадцатисекундный ролик, собранный тут же.
//   node tools/check-downloads.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed, sleep } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'

const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const name = 'Demo.Harbor.S01E01.720p.WEB-DL.mkv'
execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=24:d=20', '-f', 'lavfi', '-i', 'sine=d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', join(tmp, name)])
const lab = await seed(name, [{ path: name, data: readFileSync(join(tmp, name)) }])

// ─── Источник Torznab ───
const KEY = randomBytes(8).toString('hex')
let port = 0
const web = http.createServer((q, r) => {
  const u = new URL(q.url, 'http://x')
  if (u.searchParams.get('apikey') !== KEY) return r.writeHead(401).end()
  if (u.pathname === '/file.torrent') return r.end(lab.torrent())
  r.setHeader('content-type', 'application/xml')
  if (u.searchParams.get('t') === 'caps') return r.end('<caps><server title="Проверка"/><searching><search available="yes" supportedParams="q"/><tv-search available="yes" supportedParams="q,season,ep"/></searching></caps>')
  r.end(`<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><item><title>${name.replace('.mkv', '')}</title><size>${lab.size}</size><pubDate>Mon, 06 Jul 2026 10:00:00 +0000</pubDate><enclosure url="http://127.0.0.1:${port}/file.torrent?apikey=${KEY}" length="${lab.size}" type="application/x-bittorrent"/><torznab:attr name="seeders" value="1"/><torznab:attr name="peers" value="1"/></item></channel></rss>`)
}).listen(0, '127.0.0.1')
await new Promise(r => web.once('listening', r))
port = web.address().port

const api = await client(base)
let indexer, download, library
let failed = false
try {
  indexer = (await api('POST', '/api/admin/indexers', { name: 'Проверка', url: `http://127.0.0.1:${port}/api`, apiKey: KEY, enabled: true })).json
  need((await api('POST', `/api/admin/indexers/${indexer.id}/test`)).json.ok, 'источник отвечает')
  need(!(await api('GET', '/api/admin/indexers')).text.includes(KEY), 'ключ источника наружу не отдаётся')
  const found = await api('GET', '/api/releases?q=demo%20harbor&kind=series&season=1')
  const release = found.json.items.find(i => i.title.startsWith('Demo.Harbor'))
  need(release?.height === 720 && release.seeders === 1, 'раздача найдена и разобрана')
  need(!found.text.includes(KEY), 'ключ источника не утёк в результаты поиска')
  const inside = (await api('POST', '/api/downloads/inspect', { source: release.source })).json
  need(inside.files.length === 1 && inside.files[0].video, 'состав раздачи виден до загрузки')
  library = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'series')
  download = (await api('POST', '/api/downloads', { source: release.source, libraryId: library.id })).json
  const until = Date.now() + 45_000
  let now
  do {
    await sleep(500)
    now = (await api('GET', '/api/downloads')).json.find(d => d.id === download.id)
  } while (now.state !== 'done' && now.state !== 'error' && Date.now() < until)
  need(now.state === 'done', `загрузка закончена (${now.state} ${now.error ?? ''}, ${now.doneBytes} из ${lab.size})`)
  let title
  for (let i = 0; i < 40 && !title; i++) {
    title = (await api('GET', '/api/titles?q=harbor')).json.items[0]
    if (!title) await sleep(500)
  }
  need(title?.episodeCount === 1, 'серия сама появилась в каталоге')
  need(now.removable, 'файлы загрузки можно удалить вместе с ней')
  await api('DELETE', `/api/downloads/${download.id}?files=true`)
  download = undefined
  need(execFileSync('find', [library.path, '-name', name]).toString() === '', 'файл удалён из медиатеки')
  need(!(await api('GET', '/api/titles?q=harbor')).json.items.length, 'серии в каталоге больше нет')
} catch (e) { failed = true; console.error('✗', e.message) }
// Убираем за собой: источник, загрузку и её файл в медиатеке
if (download) await api('DELETE', `/api/downloads/${download.id}?files=true`).catch(e => console.error(e.message))
if (indexer) await api('DELETE', `/api/admin/indexers/${indexer.id}`).catch(e => console.error(e.message))
if (library) {
  const own = execFileSync('find', [library.path, '-name', name]).toString().split('\n').filter(existsSync)
  own.forEach(f => rmSync(f))
  if (own.length) await api('POST', `/api/admin/libraries/${library.id}/scan`)
}
rmSync(tmp, { recursive: true })
web.close(); web.closeAllConnections(); lab.close()
process.exit(failed ? 1 : 0)
