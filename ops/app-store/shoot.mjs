// Снимки для App Store с демо-сервера.
//
//   node ops/app-store/shoot.mjs <папка> <симулятор или mac> <сборка: …/DalyCinema-iOS.xctestrun> [en,ru,uk]
// Для Mac вместо сборки — её папка (-derivedDataPath): язык окна Xcode берёт только из схемы.
//
// Кладёт <папка>/<язык>/<IOS|TV_OS|MAC_OS>/01-имя.png — так их берёт screenshots.py. Каждому языку — свой новый гость.
import { execFileSync, spawn } from 'node:child_process'
import { mkdirSync, readFileSync, readdirSync, renameSync } from 'node:fs'
import { resolve } from 'node:path'
import { createInterface } from 'node:readline'

const [out, device, run, langs = 'en,ru,uk'] = process.argv.slice(2).map((x, i) => (i === 2 ? resolve(x) : x))
const server = process.env.SERVER ?? 'https://demo-cinema.daly.rest'
const [tv, mac] = [run.includes('tvOS'), device === 'mac']
const TALK = {
  en: { host: 'The mushroom scene is next!', guest: ['Popcorn ready', 'Wait, I need tea', 'Okay, go'] },
  ru: { host: 'Сейчас будет сцена с грибами!', guest: ['Попкорн готов', 'Подожди, я за чаем', 'Всё, поехали'] },
  uk: { host: 'Зараз буде сцена з грибами!', guest: ['Попкорн готовий', 'Зачекай, я по чай', 'Усе, поїхали'] },
}
const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 1080, maxChannels: 2, ass: true }

async function person(lang) {
  const ask = async (method, path, body, token) => {
    const r = await fetch(server + path, { method, headers: { 'accept-language': lang, ...(body && { 'content-type': 'application/json' }), ...(token && { authorization: `Bearer ${token}` }) }, body: body && JSON.stringify(body) })
    const text = await r.text()
    if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${text.slice(0, 200)}`)
    return text ? JSON.parse(text) : null
  }
  const { token } = await ask('POST', '/api/auth/demo', { name: 'iPhone', platform: 'ios' })
  return { token, ask: (m, p, b) => ask(m, p, b, token) }
}
async function leaveAt(who, titleId, positionMs) {
  const s = await who.ask('POST', '/api/playback', { titleId, caps })
  await who.ask('POST', `/api/playback/${s.id}/progress`, { positionMs, state: 'paused' })
  await who.ask('DELETE', `/api/playback/${s.id}`)
}
const words = lang => (lang === 'ru' ? {} : JSON.parse(readFileSync(new URL(`../../locales/${lang}/apps.json`, import.meta.url), 'utf8')))
const label = (lang, ru) => words(lang)[ru] ?? ru

for (const lang of langs.split(',')) {
  const [me, host] = [await person(lang), await person(lang)]
  const titles = Object.fromEntries((await me.ask('GET', '/api/titles?limit=50')).items.map(t => [t.title, t.id]))
  const [sintel, spring, sprite] = ['Sintel', 'Spring', 'Sprite Fright'].map(t => titles[t])
  // С 386-й по 401-ю секунду «Spring» — девочка с собакой в горах: снимок попадает туда, даже если компьютер занят.
  // На витрине — самый яркий кадр: просмотренное с неё уходит
  await me.ask('PUT', `/api/titles/${titles['Elephants Dream']}/watched`, { watched: true })
  await Promise.all([leaveAt(me, sintel, 196_000), leaveAt(me, spring, 383_000)])

  // Комната: второй человек ждёт на месте и пишет, когда снимающий вошёл
  const room = (await host.ask('POST', '/api/rooms', { titleId: sprite })).id
  const ws = new WebSocket(`${server.replace('http', 'ws')}/api/rooms/${room}/live`, { headers: { authorization: `Bearer ${host.token}` } })
  const say = m => ws.send(JSON.stringify(m))
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no })
  say({ type: 'ready', ready: true }); say({ type: 'seek', positionMs: 74_000 }); say({ type: 'pause', positionMs: 74_000 })
  let met = false
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data)
    if (met || m.type !== 'room' || m.room.people.length < 2) return
    met = true
    TALK[lang].guest.forEach((text, i) => setTimeout(() => say({ type: 'chat', text }), 1500 * i))
    setTimeout(() => say({ type: 'chat', text: TALK[lang].host }), 5200)
    setTimeout(() => say({ type: 'play', positionMs: 74_000 }), 2500)
  }

  const dir = resolve(out, lang, tv ? 'TV_OS' : mac ? 'MAC_OS' : 'IOS')
  mkdirSync(dir, { recursive: true })
  const env = { SHOTS: dir, PREFIX: process.env.PREFIX ?? '', TONGUE: lang, SERVER: server, TOKEN: me.token, TITLE: sintel, PLAY: spring, ROOM: room, TRACKS: label(lang, 'Озвучка и субтитры'), TOGETHER: label(lang, 'Вместе'), CLOSE: label(lang, 'Закрыть панель') }
  const test = (only, where, more, onLine) => new Promise((done) => {
    const p = spawn('xcodebuild', ['test-without-building', ...(mac ? ['-scheme', 'DalyCinema-macOS-App', '-derivedDataPath', run, 'CODE_SIGNING_ALLOWED=NO'] : ['-xctestrun', run]), '-destination', where, `-only-testing:${only}`, '-testLanguage', lang],
      { cwd: new URL('../../apps/apple', import.meta.url).pathname, env: { ...process.env, ...Object.fromEntries(Object.entries({ ...env, ...more }).map(([k, v]) => [`TEST_RUNNER_${k}`, v])) }, stdio: ['ignore', 'pipe', 'pipe'] })
    let all = ''
    for (const o of [p.stdout, p.stderr]) createInterface({ input: o }).on('line', (l) => { all += l + '\n'; onLine?.(l) })
    p.on('close', (code) => { if (code) console.log(all.split('\n').filter(l => /error:|✘/.test(l)).slice(0, 8).join('\n')); done(code) })
  })
  let code = 0
  if (mac) {
    // Последнее число — где нажать в плеере, в точках от правого края окна
    for (const [name, scene, tab, press] of [['01-home', '', ''], ['02-player', `play:${spring}`, ''], ['03-together', `join:${room}`, '', 150], ['04-tracks', `play:${sintel}`, '', 230], ['05-title', `title:${sintel}`, ''], ['06-catalog', '', 'movies']]) {
      code ||= await test('DalyCinemaMacAppTests/StoreShots', 'platform=macOS,arch=arm64', { SCENE: scene, TAB: tab, ...(press && { PRESS: String(press) }) }, (l) => {
        const w = /ОКНО (\d+)/.exec(l)
        if (w) execFileSync('screencapture', ['-x', '-o', '-l', w[1], resolve(dir, `${name}.png`)])
      })
    }
  } else code = await test(`DalyCinemaUI-${tv ? 'tvOS/TVShots' : 'iOS/HandShots'}`, `platform=${tv ? 'tvOS' : 'iOS'} Simulator,name=${device}`)
  // Снимок лежащего телефона — стоячая картинка с пометкой «повернуть»: поворачиваем по-настоящему, пометку Apple не читает
  for (const f of readdirSync(dir)) { execFileSync('ffmpeg', ['-v', 'error', '-y', '-i', resolve(dir, f), ...(mac ? ['-vf', 'split[a][b];[a]drawbox=c=black:t=fill[c];[c][b]overlay=format=auto'] : []), '-pix_fmt', 'rgb24', '-map_metadata', '-1', resolve(dir, `~${f}`)]); renameSync(resolve(dir, `~${f}`), resolve(dir, f)) }
  ws.close()
  await host.ask('DELETE', `/api/rooms/${room}`).catch(() => {})
  console.log(lang, code ? `не вышло (${code})` : 'готово', readdirSync(dir).join(' '), met || tv ? '' : '— в комнату никто не вошёл')
}
