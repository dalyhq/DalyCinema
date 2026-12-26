#!/usr/bin/env node
// Озвучки MP4 из раздачи на живом сервере, без интернета: у дорожек есть подписи, студии и виды перевода, пустая подпись не
// показывается, выбранная озвучка играет. Раздача — вымышленный фильм, собранный тут же.
//   node tools/check-voices.mjs [http://localhost:8500] [keep]
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, seed, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const name = 'Tin Harbor (2021) (1080p HD).mp4'
// Подпись, язык, каналы → студия, вид перевода, подпись в ответе
const voices = [
  ['Russian DUB from Kinopoisk HD Stereo', 'rus', 2, 'Кинопоиск', 'dub'],
  ['Russian MVO Jaskier Stereo', 'rus', 2, 'Jaskier', 'multi'],
  ['Russian DVO Pazl Voice Stereo', 'rus', 2, 'Pazl Voice', 'two'],
  ['Russian AVO M.Yarotsky Stereo', 'rus', 2, 'Яроцкий', 'author'],
  ['Ukrainian DUB from Postmodern Stereo', 'ukr', 2, 'Postmodern', 'dub'],
  ['English Stereo', 'eng', 2, null, 'unknown'],
  ['Russian DUB from Kinopoisk HD DD 5.1', 'rus', 6, 'Кинопоиск', 'dub'],
  ['Russian MVO Jaskier DD 5.1', 'rus', 6, 'Jaskier', 'multi'],
]
const args = voices.flatMap(([title, lang, ch], i) => ['-map', `${1 + i}:a`, `-metadata:s:a:${i}`, `title=${title}`, `-metadata:s:a:${i}`, `language=${lang}`, `-c:a:${i}`, ch > 2 ? 'ac3' : 'aac', `-ac:a:${i}`, String(ch)])
execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=24:d=60', ...voices.flatMap((_, i) => ['-f', 'lavfi', '-i', `sine=f=${300 + i * 50}:d=60`]),
  '-map', '0:v', '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '48', '-pix_fmt', 'yuv420p', ...args, '-movflags', '+faststart', join(tmp, name)])
const lab = await seed(name, [{ path: name, data: readFileSync(join(tmp, name)) }])
const api = await client(base)
const caps = { platform: 'web', containers: ['mp4'], video: ['h264'], audio: ['aac', 'ac3'], hdr: false, maxHeight: 1080, maxChannels: 6 }
let download
let failed = false
try {
  const library = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'movies')
  download = (await api('POST', '/api/downloads', { source: lab.torrent().toString('base64'), libraryId: library.id, keep: false })).json
  const title = await until(async () => (await api('GET', '/api/titles?q=tin%20harbor')).json.items[0], 20_000, 'фильм в каталоге')
  const play = (await api('POST', '/api/playback', { titleId: title.id, caps })).json
  const got = play.version.audio
  need(got.length === voices.length, `озвучек ${got.length}`)
  for (const [i, [label, , ch, studio, type]] of voices.entries()) {
    const a = got[i]
    need((a.studio ?? null) === studio && a.dubType === type && a.channels === ch && (a.title ?? null) === (studio ? label : null), `${label} → ${a.studio ?? '—'}, ${a.dubType}, ${a.channels}`)
  }
  const chosen = (await api('POST', '/api/playback', { titleId: title.id, caps, audioTrackId: got[7].id })).json
  need(chosen.selection.audioTrackId === got[7].id, 'выбранная озвучка принята')
  if (process.argv[3] === 'keep') { console.log(JSON.stringify({ title: title.id })); await new Promise(() => {}) }
} catch (e) { failed = true; console.error('✗', e.message) }
if (download) await api('DELETE', `/api/downloads/${download.id}?files=true`).catch(e => console.error(e.message))
rmSync(tmp, { recursive: true })
lab.close()
process.exit(failed ? 1 : 0)
