#!/usr/bin/env node
// Стикеры на экран: свои мемы и звук, чужие права, что принимается, а что нет, и бросок в комнате: одно место у всех,
// пределы, частота. Нужны медиатека фильмов, ffmpeg и psql. Всё созданное убирается.
//   node tools/check-stickers.mjs [http://localhost:8500]
import { execFileSync, spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, need, people, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const undo = [async () => rmSync(tmp, { recursive: true, force: true })]
const person = people(base, undo)
const ff = (name, ...args) => { const to = join(tmp, name); execFileSync('ffmpeg', ['-v', 'error', '-y', ...args, to]); return readFileSync(to) }
const raw = async (who, path) => { const r = await fetch(base + path, { headers: who ? { authorization: `Bearer ${who.token}` } : {} }); return { status: r.status, headers: r.headers, data: Buffer.from(await r.arrayBuffer()) } }
const sides = (data) => { const at = join(tmp, 'probe'); writeFileSync(at, data); return execFileSync('ffprobe', ['-v', 'error', '-show_entries', 'stream=codec_name,width,height:format=duration', '-of', 'csv=p=0', at]).toString().trim() }

async function sit(room, who) {
  const ws = new WebSocket(`${base.replace('http', 'ws')}/api/rooms/${room}/live`, { headers: { authorization: `Bearer ${who.token}` } })
  const got = []
  ws.addEventListener('message', e => got.push(JSON.parse(e.data)))
  await new Promise((ok, no) => { ws.addEventListener('open', ok); ws.addEventListener('error', () => no(new Error('связь с комнатой не открылась'))) })
  return { ws, say: m => ws.send(JSON.stringify(m)), stuck: () => got.filter(m => m.type === 'sticker'), got }
}

let failed = false
try {
  const api = await client(base)
  const [author, friend, stranger, admin] = [person('Автор', 'viewer'), person('Друг', 'viewer'), person('Чужой', 'viewer'), person('Хозяин', 'admin')]
  sql(`INSERT INTO friendships (user_id, friend_id) VALUES (:'a', :'b'), (:'b', :'a')`, { a: author.id, b: friend.id })
  const list = async who => (await who('GET', '/api/stickers')).json

  // ─── Картинка ───
  const png = ff('a.png', '-f', 'lavfi', '-i', 'color=red@0.5:s=1200x600,format=rgba', '-frames:v', '1')
  const first = await author('POST', `/api/stickers?name=${encodeURIComponent('  Мем\u0007 дня ')}`, png)
  const meme = first.json
  need(first.status === 200 && meme.mine && meme.name === 'Мем дня' && meme.width === 640 && meme.height === 320 && !meme.soundUrl, 'мем принят, ужат до 640 точек, имя почищено')
  const image = await raw(friend, meme.imageUrl)
  need(image.status === 200 && image.headers.get('content-type') === 'image/png' && image.headers.get('x-content-type-options') === 'nosniff' && sides(image.data).startsWith('png,640,320'), 'картинка отдаётся своим типом')
  need((await raw(null, meme.imageUrl)).status === 401, 'без входа картинку не отдают')
  const gif = ff('a.gif', '-f', 'lavfi', '-i', 'testsrc2=s=200x100:r=10:d=1')
  const alive = (await author('POST', '/api/stickers?name=gif', gif)).json
  need((await raw(author, alive.imageUrl)).data.equals(gif) && alive.width === 200, 'гифка остаётся живой')
  const bad = [Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>'), Buffer.from('<html>'), png.subarray(0, 60), Buffer.alloc(0)]
  need((await Promise.all(bad.map(b => author('POST', '/api/stickers?name=x', b)))).every(r => r.status === 400), 'svg, страница, обрывок и пустота — отказ')
  const huge = await author('POST', '/api/stickers?name=x', Buffer.alloc((4 << 20) + 1))
  need(huge.status === 400 && huge.json.error.message.includes('4 МБ'), 'больше 4 МБ — отказ с объяснением')

  // ─── Звук ───
  const wav = ff('a.wav', '-f', 'lavfi', '-i', 'sine=440:d=20')
  const voiced = (await author('POST', `/api/stickers/${meme.id}/sound`, wav)).json
  const heard = await raw(friend, voiced.soundUrl)
  const long = Number(sides(heard.data).split('\n').at(-1))
  need(heard.status === 200 && heard.headers.get('content-type') === 'audio/mp4' && long > 5.5 && long < 6.5, `из 20 секунд звука остались ${long.toFixed(1)}`)
  need((await author('POST', `/api/stickers/${meme.id}/sound`, Buffer.from('#EXTM3U\nfile:///etc/passwd\n'))).status === 400, 'плейлист вместо звука — отказ')
  need((await friend('POST', `/api/stickers/${meme.id}/sound`, wav)).status === 404 && (await friend('DELETE', `/api/stickers/${meme.id}`)).status === 404, 'чужой мем не озвучить и не удалить')
  need((await author('DELETE', `/api/stickers/${meme.id}/sound`)).json.soundUrl === null && (await raw(friend, voiced.soundUrl)).status === 404, 'звук убран')
  // Восемь секунд тишины, потом звук
  const late8 = ff('b.wav', '-f', 'lavfi', '-i', 'sine=440:d=12', '-af', "volume=enable='lt(t,8)':volume=0")
  const loud = async (from) => {
    const s = (await author('POST', `/api/stickers/${meme.id}/sound?from=${from}`, late8)).json
    writeFileSync(join(tmp, 'cut.m4a'), (await raw(author, s.soundUrl)).data)
    return Number(/max_volume: (-?[\d.]+|-inf)/.exec(spawnSync('ffmpeg', ['-i', join(tmp, 'cut.m4a'), '-af', 'volumedetect', '-f', 'null', '-']).stderr.toString())?.[1].replace('-inf', '-200'))
  }
  const [head, tail] = [await loud(0), await loud(8000)]
  need(head < -60 && tail > -30, `кусок берётся с выбранного места: ${head} и ${tail} дБ`)
  need((await author('POST', `/api/stickers/${meme.id}/sound?from=60000`, late8)).status === 400, 'место за концом звука — отказ')
  need((await author('POST', `/api/stickers/${meme.id}/sound`, Buffer.alloc((20 << 20) + 1))).json.error.message.includes('20 МБ'), 'больше 20 МБ — отказ с объяснением')
  await author('POST', `/api/stickers/${meme.id}/sound`, wav)

  // ─── Значок звука и звук поверх встроенного рисунка ───
  const q = o => new URLSearchParams(o).toString()
  const marked = (await author('POST', `/api/stickers/${meme.id}/sound?${q({ icon: '💀', color: 'red' })}`, wav)).json
  need(marked.soundIcon === '💀' && marked.soundColor === 'red' && marked.id === meme.id, 'у звука на меме свой значок')
  need((await author('POST', `/api/stickers/${meme.id}/sound?${q({ icon: '<b>', color: 'red' })}`, wav)).status === 400 && (await author('POST', `/api/stickers/crown/sound?${q({ color: 'url(x)' })}`, wav)).status === 400, 'чужой значок и цвет — отказ')
  need((await author('POST', '/api/sounds?name=x', wav)).status === 404, 'звука без картинки не бывает')
  const made = await author('POST', `/api/stickers/crown/sound?${q({ name: 'Бам', icon: '💥', color: 'orange', from: 2000 })}`, wav)
  const bam = made.json
  need(made.status === 200 && bam.mine && bam.name === 'Бам' && bam.id !== 'crown' && bam.imageUrl === '/stickers/crown.png' && bam.soundIcon === '💥' && (await raw(friend, bam.soundUrl)).status === 200, 'встроенный рисунок со звуком — новый мем')
  need((await author('POST', '/api/stickers/nope/sound', wav)).status === 404 && (await raw(author, `/api/stickers/${bam.id}/image`)).status === 404, 'выдуманный рисунок — отказ')
  const other = (await author('PATCH', `/api/stickers/${bam.id}`, { name: 'Бум', icon: '🔥', color: 'pink' })).json
  need(other.name === 'Бум' && other.soundIcon === '🔥' && other.soundColor === 'pink' && other.soundUrl === bam.soundUrl, 'значок и название меняются, звук тот же')
  need((await friend('PATCH', `/api/stickers/${bam.id}`, { icon: '💀' })).status === 404 && (await author('PATCH', `/api/stickers/${bam.id}`, { icon: 'x' })).status === 400, 'чужой значок не сменить, выдуманный не поставить')
  const his2 = (await friend('POST', '/api/stickers?name=x', png)).json
  const lent = (await friend('POST', `/api/stickers/${his2.id}/sound?like=${bam.id}`)).json
  need(lent.soundIcon === '🔥' && (await raw(friend, lent.soundUrl)).data.equals((await raw(friend, bam.soundUrl)).data), 'готовый звук друга ложится на свой мем')
  const far = (await stranger('POST', '/api/stickers?name=x', png)).json
  need((await stranger('POST', `/api/stickers/${far.id}/sound?like=${bam.id}`)).status === 404, 'звук чужого не взять')
  await friend('DELETE', `/api/stickers/${his2.id}`)
  await stranger('DELETE', `/api/stickers/${far.id}`)

  // ─── Своё видео ───
  const mov = ff('a.mov', '-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=60:d=14', '-f', 'lavfi', '-i', 'sine=440:d=14', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest')
  const shot = await author('POST', `/api/stickers?${q({ name: 'Ролик', from: 1000 })}`, mov)
  const reel = shot.json
  need(shot.status === 200 && reel.clipUrl && !reel.soundUrl && reel.width === 640 && Math.abs(reel.height - 360) < 2, 'видео принято')
  const film0 = await raw(null, reel.clipUrl)
  const about = sides(film0.data)
  need(film0.headers.get('content-type') === 'video/mp4' && about.includes('h264,720,406') && about.includes('aac') && Math.abs(Number(about.split('\n').at(-1)) - 10) < 0.3, `из 14 секунд 1080p осталось: ${about.replaceAll('\n', ' ')}, ${Math.round(film0.data.length / 1024)} КБ`)
  const slice = await fetch(base + reel.clipUrl, { headers: { range: 'bytes=0-1' } })
  need(slice.status === 206 && slice.headers.get('content-range') === `bytes 0-1/${film0.data.length}` && (await slice.arrayBuffer()).byteLength === 2, 'видео отдаётся кусками: иначе Safari не играет')
  need(sides((await raw(friend, reel.imageUrl)).data).startsWith('mjpeg,640,'), 'для лотка — кадр из видео')
  need((await author('POST', `/api/stickers/${reel.id}/sound`, wav)).status === 400, 'второй звук на видео не кладём')
  need((await author('POST', '/api/stickers?name=x', mov.subarray(0, 3000))).status === 400 && (await author('POST', '/api/stickers?name=x&from=60000', mov)).status === 400, 'обрывок видео и место за концом — отказ')
  await author('POST', '/api/stickers?name=mute', png)
  const order = await list(author)
  const loudOnes = order.map(s => !!(s.soundUrl || s.clipUrl))
  need(loudOnes.indexOf(false) > 0 && !loudOnes.slice(loudOnes.indexOf(false)).includes(true), 'со звуком — впереди')

  // ─── Кому видно ───
  const seen = (await list(friend)).find(s => s.id === meme.id)
  need(seen && !seen.mine && seen.by === 'Автор' && (await list(stranger)).length === 0, 'друг видит мем и чей он, чужой — нет')

  // ─── Бросок ───
  const lib = (await api('GET', '/api/admin/libraries')).json.find(l => l.kind === 'movies')
  const dir = join(lib.path, `Demo Sticker (2021) [${randomBytes(3).toString('hex')}]`)
  undo.push(async () => { rmSync(dir, { recursive: true, force: true }); await api('POST', `/api/admin/libraries/${lib.id}/scan`) })
  mkdirSync(dir)
  writeFileSync(join(dir, 'Demo Sticker (2021).mkv'), ff('v.mkv', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=24:d=30', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p'))
  await api('POST', `/api/admin/libraries/${lib.id}/scan`)
  const title = await until(async () => (await api('GET', '/api/titles?limit=50')).json.items.find(t => t.title === 'Demo Sticker'), 20_000, 'фильм в каталоге')
  const room = (await author('POST', '/api/rooms', { titleId: title.id })).json
  const [a, f, x] = await Promise.all([author, friend, stranger].map(w => sit(room.id, w)))
  a.say({ type: 'sticker', sticker: meme.id, x: 0.3, y: 0.4, size: 0.2, angle: 190 })
  await until(() => [a, f, x].every(m => m.stuck().length === 1), 3000, 'мем у всех')
  const [mine, his] = [a.stuck()[0], x.stuck()[0]]
  need(JSON.stringify(mine) === JSON.stringify(his) && his.x === 0.3 && his.y === 0.4 && his.size === 0.2 && his.angle === -170 && his.name === 'Автор' && his.by === author.id && his.sticker.soundUrl, 'мем прилетел всем в одно место, со звуком и поворотом')
  need((await raw(stranger, his.sticker.imageUrl)).status === 200, 'в комнате мем видит и тот, кто не в друзьях')
  f.say({ type: 'sticker', sticker: 'glasses', x: -5, y: 9, size: 40 })
  f.say({ type: 'sticker', sticker: '💀', x: 0.5, y: 0.5, size: 0.3 })
  await until(() => a.stuck().length === 3, 3000, 'встроенный и эмодзи')
  const [glasses, skull] = a.stuck().slice(1)
  need(glasses.x === 0 && glasses.y === 1 && glasses.size === 0.7 && glasses.angle === undefined && skull.sticker.id === '💀' && !skull.sticker.imageUrl, 'встроенный и эмодзи: место и размер в пределах')
  need((await fetch(base + glasses.sticker.imageUrl)).headers.get('content-type') === 'image/png', 'рисунок встроенного на месте')
  a.say({ type: 'sticker', sticker: reel.id, x: 0.5, y: 0.5, size: 0.34 })
  await until(() => x.stuck().length === 4, 3000, 'видео у всех')
  need(x.stuck()[3].sticker.clipUrl === reel.clipUrl, 'своё видео прилетело всем')
  // Чужой мем, выдуманный, путь и длинный текст
  for (const s of [meme.id, 'nope', '../../etc/passwd', '😀', 'я'.repeat(500)]) x.say({ type: 'sticker', sticker: s, x: 0.5, y: 0.5, size: 0.2 })
  await sleep(500)
  need(a.stuck().length === 4 && x.ws.readyState === 1, 'чужим и неизвестным не кинуть, связь цела')
  await sleep(6000)
  for (let n = 0; n < 20; n++) a.say({ type: 'sticker', sticker: 'crown', x: 0.5, y: 0.5, size: 0.2 })
  await sleep(700)
  const flew = f.stuck().length - 4
  need(flew >= 5 && flew <= 7, `из двадцати подряд долетели ${flew}`)

  // ─── Гифки: ключ службы держит сервер, картинки участники берут у неё сами ───
  await sleep(6000)
  const fly = (url, more = {}) => a.say({ type: 'gif', gif: { url, name: 'Кот', width: 200, height: 100, ...more }, x: 0.5, y: 0.5, size: 0.2 })
  const cat = 'https://static.klipy.com/ii/cat.webp'
  const count = f.stuck().length
  await api('PATCH', '/api/admin/settings', { gifKey: null })
  undo.unshift(() => api('PATCH', '/api/admin/settings', { gifKey: null }))
  need((await author('GET', '/api/gifs')).json === null, 'без ключа гифок нет')
  fly(cat)
  await sleep(400)
  need(f.stuck().length === count, 'и кинуть их нельзя')
  need(await api('PATCH', '/api/admin/settings', { gifKey: 'a/../b' }).then(() => false, e => e.message.includes('400')), 'ключ с путём внутри — отказ')
  const set = (await api('PATCH', '/api/admin/settings', { gifKey: 'proba-1' })).text
  need(!set.includes('proba-1') && JSON.parse(set).gifConfigured, 'ключ записан, обратно не показывается')
  sql(`UPDATE users SET max_age = 12 WHERE id = :'a'`, { a: stranger.id })
  const [g1, g2, g3] = (await Promise.all([author, friend, stranger].map(w => w('GET', '/api/gifs')))).map(r => r.json)
  need(g1.api.endsWith('/api/v1/proba-1') && g1.who !== g2.who && !g1.who.includes(author.id), 'службе видно не имя и не номер человека')
  need(g1.filter === 'medium' && g3.filter === 'high', 'детям — строгий отбор')
  fly(cat)
  await until(() => f.stuck().length === count + 1, 3000, 'гифка у друга')
  need(f.stuck().at(-1).sticker.imageUrl === cat && f.stuck().at(-1).sticker.width === 200, 'гифка прилетела всем')
  for (const url of ['https://evil.example/cat.webp', 'http://static.klipy.com/cat.webp', 'https://static.klipy.com.evil.example/x.webp', 'https://static.klipy.com@evil.example/x.webp', 'javascript:alert(1)']) fly(url)
  await sleep(500)
  need(f.stuck().length === count + 1 && a.ws.readyState === 1, 'чужие адреса не проходят, связь цела')

  // Отказы тоже тратят броски
  await sleep(6000)
  fly(cat, { voice: bam.id })
  await until(() => f.stuck().length === count + 2, 3000, 'гифка со звуком')
  need(f.stuck().at(-1).sticker.imageUrl === cat && f.stuck().at(-1).sticker.soundUrl === bam.soundUrl && f.stuck().at(-1).sticker.soundIcon === '🔥', 'звук мема ложится на гифку')
  const film = 'https://static.klipy.com/ii/cat.mp4'
  fly(cat, { clip: film })
  await until(() => f.stuck().length === count + 3, 3000, 'клип у друга')
  need(f.stuck().at(-1).sticker.clipUrl === film && f.stuck().at(-1).sticker.imageUrl === cat, 'клип прилетел всем: видео новым, картинка прежним')
  fly(cat, { clip: 'https://evil.example/cat.mp4' })
  await sleep(400)
  need(f.stuck().length === count + 3, 'чужое видео не проходит')

  const late = await sit(room.id, admin)
  await sleep(300)
  need(late.stuck().length === 0, 'вошедшему старые стикеры не показываются')
  for (const m of [a, f, x, late]) m.ws.close()

  // ─── Удаление ───
  need((await admin('DELETE', `/api/stickers/${meme.id}`)).status === 204 && (await raw(author, meme.imageUrl)).status === 404, 'администратор убирает неуместное')
  sql(`INSERT INTO stickers (user_id, name, mime, image, width, height) SELECT :'a', 'x', 'image/png', '', 1, 1 FROM generate_series(1, 60 - (SELECT count(*) FROM stickers WHERE user_id = :'a')::int)`, { a: author.id })
  const over = await author('POST', '/api/stickers?name=x', png)
  need(over.status === 400 && over.json.error.message.includes('60'), 'шестьдесят на человека, дальше — отказ')
}
catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo.reverse()) await f().catch(e => console.error('уборка:', e.message))
process.exit(failed ? 1 : 0)
