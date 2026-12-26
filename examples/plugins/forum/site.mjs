#!/usr/bin/env node
// Выдуманный форум с раздачами для примера: windows-1251, вход формой, поиск по страницам, страница раздачи. Всё живёт в памяти.
//   node site.mjs [порт]
// Имя — любое, пароль — «маяк». Имя saito сайт спросит ещё и о коде: 1234.
import { createHash, randomBytes } from 'node:crypto'
import http from 'node:http'

const port = Number(process.argv[2] ?? 4546)
const PAGE = 10
const word = () => randomBytes(12).toString('hex')
const sha = data => createHash('sha1').update(data).digest()
const safe = s => String(s ?? '').replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)

// ─── Кодировка ───
const cp1251 = new TextDecoder('windows-1251')
const codes = new Map(Array.from({ length: 256 }, (_, i) => [cp1251.decode(Uint8Array.of(i)), i]))
const encode = text => Buffer.concat([...text].map(c => codes.has(c) ? Buffer.of(codes.get(c)) : Buffer.from(`&#${c.codePointAt(0)};`)))
const read = s => cp1251.decode(Buffer.from(s.replaceAll('+', ' ').replace(/%([0-9a-f]{2})/gi, (_, h) => String.fromCharCode(parseInt(h, 16))), 'latin1'))
const fields = text => Object.fromEntries(text.split('&').filter(Boolean).map(p => p.split('=').map(read)))

// ─── Раздачи ───
const bencode = v => typeof v === 'number' ? Buffer.from(`i${v}e`)
  : typeof v === 'string' || Buffer.isBuffer(v) ? Buffer.concat([Buffer.from(`${Buffer.byteLength(v)}:`), Buffer.from(v)])
  : Array.isArray(v) ? Buffer.concat([Buffer.from('l'), ...v.map(bencode), Buffer.from('e')])
  : Buffer.concat([Buffer.from('d'), ...Object.keys(v).sort().flatMap(k => [bencode(k), bencode(v[k])]), Buffer.from('e')])
const PIECE = 16 << 20
const topics = Array.from({ length: 36 }, (_, i) => {
  const [id, film, height] = [i + 1, ['Маяк', 'Станция', 'Северный ветер'][i % 3], [2160, 1080, 720][Math.floor(i / 3) % 3]]
  const [mb, year] = [700 + i * 130, 2024 - Math.floor(i / 9)]
  const files = [{ path: `${film}.${year}.${height}p.mkv`, mb: mb - 1 }, { path: `${film}.${year}.srt`, mb: 1 }]
  // Содержимого нет ни у кого: файл настоящий, но скачивать по нему нечего
  const pieces = Buffer.concat(Array.from({ length: Math.ceil(mb * 2 ** 20 / PIECE) }, (_, n) => sha(`${id}/${n}`)))
  const info = { 'files': files.map(f => ({ length: f.mb * 2 ** 20, path: [f.path] })), 'name': `${film} (${year})`, 'piece length': PIECE, pieces }
  const studio = ['Студия «Причал»', 'Голос Миры'][i % 2]
  return {
    id, mb, files, studio, title: `${film} / реж. Анна Сайто [${year}, WEB-DL ${height}p] ${studio}`, up: 40 - i, down: i % 5,
    at: new Date(Date.now() - i * 7 * 3600_000), torrent: bencode({ info }), hash: sha(bencode(info)).toString('hex'),
  }
})
const volume = mb => mb >= 1024 ? `${(mb / 1024).toFixed(2).replace('.', ',')} ГБ` : `${mb} МБ`
const MONTHS = 'Янв Фев Мар Апр Май Июн Июл Авг Сен Окт Ноя Дек'.split(' ')
const two = n => String(n).padStart(2, '0')
const date = d => `${two(d.getUTCDate())}-${MONTHS[d.getUTCMonth()]}-${two(d.getUTCFullYear() % 100)} ${two(d.getUTCHours())}:${two(d.getUTCMinutes())}`

// ─── Страницы ───
const [tokens, sessions, waiting] = [new Set(), new Map(), new Map()]
const token = () => { const t = word(); tokens.add(t); return t }
const page = (name, body) => `<!doctype html><title>Причал</title><meta name=viewport content="width=device-width">
<style>body{font:16px system-ui;max-width:900px;margin:5vh auto;padding:0 20px}input{font:inherit;padding:6px}td{padding:6px 10px}</style>
<h1><a href="/">Причал</a></h1>${name ? `<p>${safe(name)} · <a href="/new">Новое</a> · <a href="/out">Выйти</a></p><form action="/find"><input name=nm><input type=submit value="Искать"></form>` : ''}${body}`
const door = error => page('', `${error ? `<p class=error>${error}</p>` : ''}<form action="/enter" method=post><input type=hidden name=token value=${token()}>
<input name=user placeholder="Имя"> <input name=pass type=password placeholder="Пароль"> <input type=submit name=go value="Вход"></form>`)
const code = error => page('', `${error ? `<p class=error>${error}</p>` : ''}<form action="/code" method=post><input type=hidden name=token value=${token()}><input name=code placeholder="Код"> <input type=submit value="Дальше"></form>`)
const list = (name, found, start, link, words = '') => page(name, found.length === 0 ? '<p class=none>Ничего не найдено</p>' : `<table><tr><th>Раздача<th>Размер<th>Раздают<th>Качают<th>Добавлена</tr>
${found.slice(start, start + PAGE).map(t => `<tr class=topic><td><a class=name href="/topic?id=${t.id}${words && `&amp;hilit=${words}`}">${safe(t.title)}</a><td class=size>${volume(t.mb)}<td class=up>${t.up}<td class=down>${t.down}<td class=date>${date(t.at)}</tr>`).join('\n')}</table>
<p>${Array.from({ length: Math.ceil(found.length / PAGE) }, (_, n) => `<a href="${link}start=${n * PAGE}">${n + 1}</a>`).join(' ')}</p>`)

http.createServer(async (q, r) => {
  const u = new URL(q.url, `http://127.0.0.1:${port}`)
  let text = ''
  for await (const c of q) text += c
  const [form, ask] = [fields(text), fields(u.search.slice(1))]
  const sid = /sid=(\w+)/.exec(q.headers.cookie ?? '')?.[1]
  const name = sessions.get(sid)
  const html = (body, headers = {}) => r.writeHead(200, { 'content-type': 'text/html; charset=windows-1251', ...headers }).end(encode(body))
  const enter = (who, to = sessions) => { const s = word(); to.set(s, who); return { 'set-cookie': `sid=${s}; Path=/; HttpOnly` } }

  if (u.pathname === '/enter') {
    if (!tokens.delete(form.token) || form.go !== 'Вход') return html(door('Форма устарела, откройте страницу заново'))
    if (!form.user || form.pass !== 'маяк') return html(door('Имя или пароль неверны'))
    return form.user === 'saito' ? html(code(), enter(form.user, waiting)) : r.writeHead(302, { location: '/', ...enter(form.user) }).end()
  }
  if (u.pathname === '/code' && waiting.has(sid)) {
    if (!tokens.delete(form.token) || form.code !== '1234') return html(code('Код неверен'))
    return r.writeHead(302, { location: '/', ...enter(waiting.get(sid)) }).end()
  }
  if (!name) return html(door())
  const start = Number(ask.start) || 0
  if (u.pathname === '/' || u.pathname === '/new') return html(list(name, topics, start, '/new?'))
  if (u.pathname === '/find') {
    const words = (ask.nm ?? '').toLowerCase().split(/\s+/).filter(Boolean)
    const asked = [...encode(ask.nm ?? '')].map(b => `%${b.toString(16)}`).join('')
    return html(list(name, topics.filter(t => words.every(w => t.title.toLowerCase().includes(w))), start, `/find?nm=${asked}&amp;`, asked))
  }
  const t = topics.find(t => t.id === Number(ask.id))
  if (t && u.pathname === '/topic') {
    return html(page(name, `<h2>${safe(t.title)}</h2><p>Озвучка: <span class=studio>${t.studio}</span></p>
<ul class=files>${t.files.map(f => `<li><span>${f.path}</span> <i>${volume(f.mb)}</i>`).join('')}</ul>
<p><a class=file href="/file?id=${t.id}">Скачать .torrent</a> · <a class=magnet href="magnet:?xt=urn:btih:${t.hash}">magnet</a></p>`))
  }
  if (t && u.pathname === '/file') return r.writeHead(200, { 'content-type': 'application/x-bittorrent' }).end(t.torrent)
  if (u.pathname === '/out') { sessions.delete(sid); return r.writeHead(302, { location: '/' }).end() }
  r.writeHead(404, { 'content-type': 'text/html; charset=windows-1251' }).end(encode(page(name, 'Такой страницы нет')))
}).listen(port, '127.0.0.1', () => console.log(`Форум: http://127.0.0.1:${port}`))
