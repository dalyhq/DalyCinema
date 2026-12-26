#!/usr/bin/env node
// Плагины и вход по форме на живом сервере, без интернета: свой сайт на 127.0.0.1, свой раздающий, плагин-марионетка,
// которым управляет эта проверка, и три настоящих примера из examples/plugins. Всё созданное убирается.
// Нужны медиатека сериалов хотя бы с одной серией, ffmpeg, psql, cargo и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
// Для примеров нужна ещё цель wasm32-unknown-unknown у stable; нет её — эта часть пропускается, о чём будет сказано.
//   node tools/check-plugins.mjs [http://localhost:8500]
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, people, root, seed, sleep, sql, until } from './lab.mjs'
import { puppet, stage, Stop } from './puppet.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = randomBytes(3).toString('hex')
const SECRET = `ключ&${randomBytes(9).toString('hex')}`
const PASSWORD = `п@роль ${randomBytes(9).toString('hex')}`
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-'))
const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
const undo = []
const person = people(base, undo)
const sha = data => createHash('sha256').update(data).digest('hex')
const listen = async (handler) => {
  const s = http.createServer(handler).listen(0, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return s.address().port
}

// ─── Раздача ───
const name = `Demo.Pier.${tag}.S01E01.720p.WEB-DL.mkv`
execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=24:d=20', '-f', 'lavfi', '-i', 'sine=d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', join(tmp, name)])
const lab = await seed(name, [{ path: name, data: readFileSync(join(tmp, name)) }])
undo.push(async () => lab.close())

// ─── Сайт ───
let site = 0
let stray = 0
let mute = false
const seen = { pages: [], queries: [], events: [], subs: [], logins: 0, latest: 0 }
let session = ''
let broken = false
const other = await listen((q, r) => { stray++; r.end('чужой сайт') })
const files = new Map()
const puppets = stage((call, host) => act(call, host))
site = await listen(async (q, r) => {
  const chunks = []
  for await (const c of q) chunks.push(c)
  const body = Buffer.concat(chunks)
  const u = new URL(q.url, 'http://x')
  if (u.pathname === '/puppet') return puppets(q, r, body)
  if (files.has(u.pathname)) return r.end(files.get(u.pathname))
  if (u.pathname === '/away') return r.writeHead(302, { location: `http://127.0.0.1:${other}/loot` }).end()
  if (u.pathname === '/big') return r.end(Buffer.alloc((16 << 20) + 1, 65))
  if (u.pathname === '/enter') {
    const f = new URLSearchParams(body.toString())
    if (f.get('token') !== 'скрытое' || f.get('user') !== 'anna' || ![PASSWORD, SECRET].includes(f.get('pass'))) return r.end(loginPage)
    seen.logins++
    session = randomBytes(12).toString('hex')
    return r.writeHead(302, { 'location': '/home', 'set-cookie': `sid=${session}; Path=/; HttpOnly` }).end()
  }
  const inside = session && (q.headers.cookie ?? '').includes(`sid=${session}`)
  const pages = {
    '/login': () => loginPage,
    '/home': () => '<a class=out>Выйти</a>',
    // Сайт повторяет на странице и сессию, и пароль: наружу они выйти не должны
    '/find': () => `<i>${session} ${PASSWORD}</i><div class=row><a href="/file.torrent">Demo Pier ${tag} S01E01 720p</a><b>1.5 GB</b></div>`,
    '/file.torrent': () => lab.torrent(),
  }
  if (!pages[u.pathname]) return r.writeHead(404).end()
  if (['/find', '/file.torrent', '/home'].includes(u.pathname) && !inside) return r.end(loginPage)
  r.end(pages[u.pathname]())
})
/** Написан по договору 1 и собирается его же набором. */
const OLD = `use dalycinema_plugin::*;
const SITE: &str = concat!("http://", env!("OLD_SITE"));
struct Old;
impl Plugin for Old {
    fn about() -> About {
        About::new(env!("OLD_KEY"), "Старый", "1.0.0").provides(&[Can::Indexer, Can::Shelves]).hosts(&[env!("OLD_SITE")])
            .setting(Setting::text("user", "Имя").required()).setting(Setting::secret("pass", "Пароль").required())
    }
    fn search(q: Query) -> Result<Vec<Release>> {
        let page = fetch(format!("{SITE}/find")).query("q", q.words.join(" ")).send()?.ok()?;
        if page.has("#login")? { return Err(Error::login()); }
        let rows = page.select("div.row", &[("title", "a"), ("id", "a@href"), ("size", "b")])?;
        Ok(rows.into_iter().map(|r| Release { title: r.text("title"), id: r.get("id"), size_bytes: size(&r.text("size")), ..Release::default() }).collect())
    }
    fn resolve(r: Release) -> Result<Link> {
        Ok(Link::Url(r.id.or_fail("нет адреса")?))
    }
    fn login() -> Result<()> {
        let form = fetch(format!("{SITE}/login")).send()?.select("#login", &[("token", "input[name=token]@value")])?;
        let (user, pass): (String, String) = (setting("user")?.unwrap_or_default(), setting("pass")?.unwrap_or_default());
        let home = post(format!("{SITE}/enter")).form(&[("token", &form[0].text("token")), ("user", &user), ("pass", &pass)]).send()?;
        if home.has("a.out")? { Ok(()) } else { fail("не пустили") }
    }
    fn shelves() -> Result<Vec<Shelf>> {
        let n = store_get::<u32>("n")?.unwrap_or(0) + 1;
        store_set("n", &n)?;
        Ok(vec![Shelf { key: "one".into(), title: format!("Вызов {n}"), items: vec![ShelfItem { tmdb: Some(10378), anilist: None, kind: "movie".into() }] }])
    }
}
export_plugin!(Old);
`
const loginPage = '<form id=login action="/enter" method=post><input type=hidden name=token value="скрытое"><input name=user><input type=password name=pass></form>'
const here = `http://127.0.0.1:${site}`

/** Что делает марионетка. Слово запроса выбирает и её проделки. */
async function act({ call, arg }, host) {
  const get = (url, more) => host({ op: 'fetch', method: 'GET', url, ...more })
  if (call === 'search') {
    seen.queries.push(arg)
    if (broken) throw new Error(`сайт сломан, ключ ${SECRET}`)
    const q = arg.words.join(' ')
    if (q === 'петля') throw new Stop('l')
    if (q === 'память') throw new Stop('m')
    if (q === 'паника') throw new Stop('u')
    if (q === 'чужой') await get(`http://127.0.0.1:${other}/`)
    if (q === 'имя') await get(`http://localhost:${site}/home`)
    if (q === 'наружу') await get(`${here}/away`)
    if (q === 'много') await get(`${here}/big`)
    if (q === 'ложь') return Buffer.from([255, 255, 255, 127, 1])
    if (q === 'память сервера') {
      await host({ op: 'storeSet', key: 'a', value: JSON.stringify('был') })
      const before = (await host({ op: 'storeGet', key: 'a' })).ok
      await host({ op: 'storeSet', key: 'b', value: 'x'.repeat(1 << 20) }).then(() => { throw new Error('поместилось лишнее') }, (e) => { if (!e.message.includes('1 МБ')) throw e })
      return [{ title: `Помню ${before}`, link: 'magnet:?xt=urn:btih:0' }]
    }
    const key = (await host({ op: 'setting', key: 'key' })).ok
    await host({ op: 'log', level: 'warn', text: `ищу «${q}» с ключом ${key}` })
    // Без входа сайт отвечает страницей входа
    const page = await get(`${here}/find`)
    const rows = (await host({ op: 'select', rows: '.row', fields: [['title', 'a'], ['link', 'a@href'], ['size', 'b']], xml: false, base: page.ok.url }, page.bytes)).ok
    if (!rows.length) throw Object.assign(new Error('сайт просит войти'), { code: 'login' })
    return [
      { title: rows[0].title, link: rows[0].link, sizeBytes: lab.size, seeders: 3, leechers: 1, published: '2026-12-20' },
      { title: `Demo Pier ${tag} S01E01 1080p`, id: mute ? 'закрытая' : `для resolve ${key}`, sizeBytes: 5 << 20, seeders: 1 },
      { title: 'Без ссылки и без номера' }, { title: 'Чужая схема', link: 'file:///etc/passwd' },
    ]
  }
  if (call === 'login') {
    const key = (await host({ op: 'setting', key: 'key' })).ok
    const form = Object.entries({ token: 'скрытое', user: 'anna', pass: key })
    const page = await host({ op: 'fetch', method: 'POST', url: `${here}/enter`, form })
    if (!page.bytes.toString().includes('Выйти')) throw new Error('не пустили')
    return null
  }
  if (call === 'inspect') {
    seen.pages.push(arg)
    return { height: 2160, langs: ['Русский'], studios: ['Причальная'], subs: ['eng'], files: [1, 2].map(n => ({ path: `Demo Pier S01E0${n}.mkv`, sizeBytes: 5 << 20 })) }
  }
  if (call === 'resolve' && arg.id && mute) throw new Error('сайт не отдал файл')
  if (call === 'resolve') return arg.id === `для resolve ${SECRET}` ? { json: {}, tail: lab.torrent() } : { magnet: 'magnet:?xt=urn:btih:1' }
  if (call === 'findSubtitles') { seen.subs.push(arg); return [{ id: 'один/два', name: 'Причал', lang: 'rus', note: 'от марионетки' }, { id: 'en', name: 'Pier', lang: 'en' }] }
  if (call === 'getSubtitles') return { json: { name: `${arg}.srt` }, tail: Buffer.from('1\n00:00:01,000 --> 00:00:02,000\nПричал\n') }
  if (call === 'shelves') return [{ key: 'demo', title: `Полка ${tag}`, items: [{ tmdb: NUMBER, kind: 'series' }, { tmdb: NUMBER, kind: 'movie' }] }]
  if (call === 'event') { seen.events.push(arg); return null }
  throw Object.assign(new Error('не умею'), { code: 'unsupported' })
}
/** Такого номера у TMDB нет: полка собирается только из базы. */
const NUMBER = 900_000_000 + Math.floor(Math.random() * 1e8)

const about = (version, hosts = [], more = {}) => ({
  key: `check-${tag}`, name: `Марионетка ${tag}`, version, description: 'Проверка', author: 'DalyCinema', homepage: 'https://plugins.example/',
  provides: ['indexer', 'subtitles', 'shelves', 'events'], hosts: [`127.0.0.1:${site}`, ...hosts],
  settings: [
    { key: 'key', label: 'Ключ', kind: 'secret', required: true }, { key: 'limit', label: 'Сколько', kind: 'number', default: 5 },
    { key: 'sort', label: 'Порядок', kind: 'choice', options: [{ value: 'new', label: 'новые' }, { value: 'old', label: 'старые' }] }, { key: 'loud', label: 'Подробно', kind: 'switch' },
  ], ...more,
})
/** Точный набор полей: лишнее и пропавшее видно сразу. */
const shaped = (v, fields, what) => need(Object.keys(v).sort().join() === fields.split(' ').sort().join(), `поля: ${what}`)
const SHOWN = 'key name version description author homepage provides hosts settings sha256 sizeBytes icon screenshots links changelog readme categories access roles schedule page link license signIn'

let failed = false
const api = await client(base)
const get = async path => (await api('GET', path)).json
/** Запрос, который должен получить отказ. Возвращает его текст. */
const refused = async (method, path, body, raw) => {
  const r = raw ? await upload(raw).then(() => null, e => e) : await api(method, path, body).then(() => null, e => e)
  if (!r) throw new Error(`${method} ${path}: ждали отказа`)
  return r.message
}
const cookie = await (async () => {
  const r = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/json' }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
  return r.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
})()
async function upload(wasm) {
  const r = await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { cookie, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/wasm' }, body: wasm })
  if (!r.ok) throw new Error(`${r.status} ${await r.text()}`)
  return r.json()
}
const install = async offer => (await api('POST', '/api/admin/plugins', { token: offer.token })).json
const change = async (id, body) => (await api('PATCH', `/api/admin/plugins/${id}`, body)).json
const test = async (id, q) => (await api('POST', `/api/admin/plugins/${id}/test`, q === undefined ? {} : { q })).json

try {
  // ─── Установка ───
  const [v1, v2, old] = [puppet(about('1.0.0'), site), puppet(about('1.10.0', ['*.films.example']), site, 3), puppet(about('1.0.0'), site, 7)]
  files.set('/p/one.wasm', v1).set('/p/two.wasm', v2)
  need((await refused('POST', '…', null, Buffer.from('MZ не плагин'))).includes('не модуль WebAssembly'), 'мусор вместо файла — понятный отказ')
  need((await refused('POST', '…', null, old)).includes('договора 7'), 'другая версия договора — понятный отказ')
  need((await refused('POST', '…', null, Buffer.alloc((20 << 20) + 1))).includes('20 МБ') && (await refused('POST', '…', null, Buffer.alloc(13 << 20))).includes('не модуль'), 'файл больше 20 МБ не принят, 13 МБ доходят до проверки')
  need((await refused('POST', '…', null, puppet(about('1.0.0', ['*']), site))).includes('слишком широкий адрес'), '«куда угодно» плагину не разрешить')
  need((await refused('POST', '/api/admin/plugins/inspect', { url: `${here}/p/one.wasm`, sha256: sha(v2) })).includes('сумма не совпала'), 'подменённый файл не прошёл сверку')
  const offer = (await api('POST', '/api/admin/plugins/inspect', { url: `${here}/p/one.wasm`, sha256: sha(v1).toUpperCase() })).json
  shaped(offer, `token replaces newHosts newAccess updatedAt ${SHOWN}`, 'предложение')
  need(offer.replaces === null && !offer.newHosts.length && offer.sha256 === sha(v1) && offer.hosts[0] === `127.0.0.1:${site}`, 'видно, что за плагин и куда он ходит')
  let p = await install(offer)
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
  shaped(p, `id values hasSecrets enabled home viaAgent update lastError needsLogin lastOkAt stats versions autoUpdate hasPage restingUntil updatedAt sharedAccount personal account oauth abilities people ${SHOWN}`, 'плагин')
  need(!p.enabled && !p.home && p.update === null && p.lastError === null && !p.hasSecrets.length && !Object.keys(p.values).length, 'поставлен выключенным')
  need((await refused('POST', '/api/admin/plugins', { token: offer.token })).includes('устарело'), 'предложение одноразовое')
  const source = async () => (await get('/api/admin/indexers')).find(i => i.pluginId === p.id)
  need(!await source(), 'пока выключен, среди источников его нет')

  // ─── Настройки ───
  await api('PATCH', `/api/admin/plugins/${p.id}`, { enabled: true })
  need((await api('POST', `/api/admin/plugins/${p.id}/test`, {})).json.error.includes('общего у'), 'ключ сайта — дело каждого: без общего включить можно, но проверка зовёт подключить свой')
  await api('PATCH', `/api/admin/plugins/${p.id}`, { enabled: false })
  for (const values of [{ limit: 'много' }, { sort: 'другое' }, { loud: 'да' }, { чужое: 1 }]) await refused('PATCH', `/api/admin/plugins/${p.id}`, { values })
  p = await change(p.id, { values: { key: SECRET, limit: 7, sort: 'old', loud: false } })
  need(JSON.stringify(p.hasSecrets) === '["key"]' && p.values.limit === 7 && p.values.sort === 'old' && p.values.loud === false && !('key' in p.values) && !JSON.stringify(p).includes(SECRET), 'настройки сохранены, секрет наружу не отдаётся')
  p = await change(p.id, { values: { limit: '' } })
  need(!('limit' in p.values) && p.values.sort === 'old' && p.hasSecrets.length === 1, 'пустая строка убирает только своё')
  const closed = await test(p.id, 'пристань')
  shaped(closed, 'ok error code items', 'проверка')
  need(!closed.ok && closed.items === null && closed.error.includes('домашнюю сеть'), 'домашняя сеть закрыта, пока её не открыли')
  p = await change(p.id, { home: true })
  const tried = await test(p.id, 'пристань')
  need(tried.ok && tried.error === null && tried.items.length === 4 && tried.items[0].note.includes('раздают 3') && tried.items.at(-1).note === 'en' && !(await source()), 'проверить можно и выключенный')
  need(seen.logins === 1, 'сайт попросил войти — плагин вошёл, и вызов повторился')

  // Зацикленный займёт свои 30 секунд — а сервер тем временем работает дальше
  const looped = test(p.id, 'петля')
  const started = Date.now()

  // ─── Источник ───
  p = await change(p.id, { enabled: true })
  const s = await source()
  need(s.kind === 'plugin' && s.url === '' && s.config === null && s.enabled && s.hasLogin === false && !s.hasKey && !s.hasCookie, 'включён — появился среди источников')
  need((await api('PATCH', `/api/admin/indexers/${s.id}`, { priority: 3 })).json.priority === 3, 'порядок меняется')
  for (const body of [{ url: 'https://a.example' }, { name: 'Другое' }, { cookie: 'a=b' }, { kind: 'html', config: { rows: 'a', fields: {} } }]) await refused('PATCH', `/api/admin/indexers/${s.id}`, body)
  need((await refused('DELETE', `/api/admin/indexers/${s.id}`)).includes('вместе с плагином') && (await source()).name === `Марионетка ${tag}`, 'остальное правится и удаляется только вместе с плагином')
  need((await api('POST', `/api/admin/indexers/${s.id}/test`)).json.ok, 'проверка источника')
  const found = await api('GET', `/api/releases?q=${encodeURIComponent('demo pier')}&kind=series&season=1`)
  const mine = found.json.items.filter(i => i.indexer === s.name)
  need(mine.length === 2 && mine[0].height === 720 && mine[0].seeders === 3 && mine[0].publishedAt.startsWith('2026-12-20') && mine[1].height === 1080, 'раздачи в общем поиске, заголовки разобраны, мусор отброшен')
  need(!found.text.includes(SECRET) && !found.text.includes(session), 'секрета и сессии в выдаче нет')
  need(seen.logins === 1, 'сессия хранится между вызовами')
  const film = (await get('/api/titles?kind=series&limit=100')).items.find(t => t.year)
  const file = sql(`SELECT f.id FROM files f WHERE f.title_id = :'id' AND f.kind = 'video' AND NOT f.missing LIMIT 1;`, { id: film.id })
  const was = sql(`SELECT coalesce(tmdb_id::text, 'NULL') FROM titles WHERE id = :'id';`, { id: film.id })
  sql(`UPDATE titles SET tmdb_id = ${NUMBER} WHERE id = :'id';`, { id: film.id })
  undo.unshift(async () => { sql(`UPDATE titles SET tmdb_id = ${was} WHERE id = :'id';`, { id: film.id }) })
  const byHand = await get(`/api/admin/titles/${film.id}/releases?q=${encodeURIComponent('пирс')}`)
  const asked = seen.queries.at(-1)
  need(byHand.items.some(i => i.indexer === s.name && i.rejected) && asked.words[0] === 'пирс' && asked.tmdb === NUMBER && asked.year === film.year && ['series', 'anime'].includes(asked.kind), 'ручной поиск: плагин знает номер и год, а отказ объяснён')

  const library = (await get('/api/admin/libraries')).find(l => l.kind === 'series')
  const grab = async (r, what) => {
    const d = (await api('POST', '/api/downloads', { source: r.source, libraryId: library.id })).json
    const drop = () => api('DELETE', `/api/downloads/${d.id}?files=true`)
    undo.unshift(drop)
    const done = await until(async () => (await get('/api/downloads')).find(x => x.id === d.id && ['done', 'error'].includes(x.state)), 45_000, what)
    need(done.state === 'done', `${what} (${done.error ?? 'готово'})`)
    await drop()
    undo.splice(undo.indexOf(drop), 1)
  }
  session = 'сайт забыл'
  await refused('POST', '/api/downloads/inspect', { source: mine[0].source })
  const again = (await get(`/api/releases?q=${encodeURIComponent('demo pier')}&kind=series`)).items.filter(i => i.indexer === s.name)
  need(seen.logins === 2 && again.length === 2, 'сессия кончилась — плагин вошёл заново')
  await grab(again[0], 'загрузка по ссылке плагина, с его cookie')
  await grab(again[1], 'загрузка через resolve: файл отдал сам плагин')
  need((await source()).stats.taken === 2 && (await source()).stats.searches >= 3, 'статистика ведётся')

  // ─── Проказы ───
  const errors = {}
  for (const q of ['память', 'паника', 'чужой', 'имя', 'наружу', 'много', 'ложь']) errors[q] = (await test(p.id, q)).error
  need(errors['память'].includes('64 МБ') && errors['паника'].includes('в его журнале') && errors['ложь'].includes('не по договору'), 'съеденная память, паника и враньё — только ошибка плагина')
  need(errors['чужой'].includes('нет в его описании') && errors['имя'].includes('localhost') && errors['наружу'].includes('нет в его описании') && stray === 0, 'чужой адрес и переадресация к нему закрыты')
  need(errors['много'].includes('16 МБ'), 'слишком большой ответ не читается')
  need((await test(p.id, 'память сервера')).items[0].title === 'Помню "был"', 'память между вызовами есть, больше 1 МБ в неё не положить')
  need((await api('GET', '/api/health')).json.ok, 'сервер жив')

  // ─── Субтитры ───
  const loader = person('Проверка: переводчик', 'downloader')
  const viewer = person('Проверка: зритель', 'viewer')
  const hunt = await loader('GET', `/api/versions/${file}/subtitles/find?lang=ru`)
  shaped(hunt.json[0], 'pluginId plugin icon id name lang note sure', 'найденные субтитры')
  need(hunt.json.length === 1 && hunt.json[0].lang === 'ru' && hunt.json[0].plugin === p.name && seen.subs.at(-1).tmdb === NUMBER && seen.subs.at(-1).season > 0 && !seen.subs.at(-1).file.includes('/'), 'субтитры найдены, плагин знает серию и имя файла')
  need((await viewer('GET', `/api/versions/${file}/subtitles/find`)).status === 403, 'зритель субтитры не ищет')
  const taken = (await loader('POST', `/api/versions/${file}/subtitles/take`, { pluginId: p.id, id: 'один/два' })).json
  let uploaded = true
  undo.unshift(async () => { if (uploaded) await api('DELETE', `/api/subtitles/${taken.id}`) })
  need(taken.uploaded && taken.lang === 'ru' && taken.title === 'Причал' && taken.format === 'srt', 'и добавлены дорожкой')
  const episode = sql(`SELECT episode_id FROM file_episodes WHERE file_id = :'file' LIMIT 1;`, { file })
  const play = async (who) => {
    const r = (await who('POST', '/api/playback', { titleId: film.id, episodeId: episode, versionId: file, caps })).json
    await who('DELETE', `/api/playback/${r.id}`)
    return r.findSubtitles
  }
  need(await play(loader) === true && await play(viewer) === false, 'плеер знает, кому предлагать поиск')

  // Медиатека просит субтитры сама: один раз находит, второй раз не спрашивает
  await api('DELETE', `/api/subtitles/${taken.id}`)
  uploaded = false
  // Русские субтитры могут уже лежать рядом с серией — тогда искать нечего. На время проверки они «немецкие»
  const own = sql(`UPDATE tracks SET lang = 'de' WHERE kind = 'subtitle' AND lang = 'ru' AND NOT uploaded AND file_id IN (
    SELECT id FROM files WHERE title_id = :'id') RETURNING id;`, { id: film.id }).split('\n').filter(Boolean)
  undo.unshift(async () => { if (own.length) sql(`UPDATE tracks SET lang = 'ru' WHERE id = ANY('{${own}}');`) })
  const home = sql(`SELECT library_id FROM files WHERE id = :'file';`, { file })
  const langs = list => api('PATCH', `/api/admin/libraries/${home}`, { options: { subtitleLangs: list } })
  undo.unshift(() => langs([]))
  const auto = () => sql(`SELECT count(*) FROM tracks WHERE file_id = :'file' AND uploaded AND lang = 'ru';`, { file })
  await langs(['ru'])
  await until(() => auto() === '1', 60000, 'субтитры сами')
  need(sql(`SELECT count(*) FROM subtitle_tries WHERE file_id = :'file' AND lang = 'ru';`, { file }) === '1', 'недостающие субтитры медиатека нашла сама')
  await until(() => sql(`SELECT count(*) FROM jobs WHERE state <> 'failed' AND kind IN ('scan', 'subtitles');`) === '0', 60000, 'задачи')
  const spoken = seen.subs.length
  await api('POST', `/api/admin/libraries/${home}/scan`)
  await sleep(4000)
  need(auto() === '1' && seen.subs.length === spoken, 'и больше о том же не спрашивает')

  // ─── Полки ───
  const shelf = async who => (await who('GET', '/api/explore')).json.shelves.find(x => x.id === `plugin-check-${tag}-demo`)
  const shown = await shelf(viewer)
  need(shown?.title === `Полка ${tag}` && shown.more === false && shown.items.length === 1 && shown.items[0].titleId === film.id && shown.items[0].available, 'полка плагина — в «Обзоре», номер стал карточкой')
  const limit = body => api('PATCH', `/api/admin/users/${viewer.id}`, body)
  await limit({ maxAge: 0 })
  need(!await shelf(viewer), 'возраст действует и на неё')
  await limit({ maxAge: null, libraryIds: [] })
  need(!await shelf(viewer), 'и доступ к медиатекам')
  await limit({ libraryIds: null })
  need(await shelf(viewer), 'сняли ограничения — вернулась')

  // ─── Отказы и события ───
  const looping = await looped
  need(!looping.ok && looping.error.includes('не уложился') && Date.now() - started < 45_000, `зацикленный остановлен, сервер при этом работал (${Math.round((Date.now() - started) / 1000)} с)`)
  broken = true
  for (let i = 0; i < 5; i++) await api('POST', `/api/admin/indexers/${s.id}/test`)
  const resting = await source()
  need(resting.pausedUntil && resting.lastError.includes('сайт сломан') && !JSON.stringify(resting).includes(SECRET), 'после пяти отказов источник отдыхает, секрета в ошибке нет')
  const event = await until(async () => seen.events.find(e => e.kind === 'problem' && e.title.includes(tag)), 10_000, 'событие о неполадке')
  need(event.text && event.url.startsWith('http') && event.at, 'событие пришло плагину')
  broken = false
  const lines = await api('GET', `/api/admin/plugins/${p.id}/log`)
  shaped(lines.json[0], 'at level text', 'строка журнала')
  need(lines.json.some(l => l.level === 'warn' && l.text.includes('с ключом •••')) && lines.json.some(l => l.level === 'error' && l.text.includes('64 МБ')) && !lines.text.includes(SECRET), 'журнал ведётся, секреты в нём закрыты')

  // ─── Каталог и обновление ───
  const entry = (version, url, wasm) => ({ version, url, sha256: sha(wasm) })
  files.set('/p/catalog.json', JSON.stringify({ name: `Каталог ${tag}`, plugins: [{ key: `check-${tag}`, name: 'Марионетка', description: 'Проверка', author: 'DalyCinema', versions: [entry('1.0.0', 'one.wasm', v1), entry('1.10.0', 'two.wasm', v2), entry('1.9.0', 'one.wasm', v1)] }] }))
  need((await refused('POST', '/api/admin/plugins/catalogs', { url: `${here}/p/one.wasm` })).includes('не каталог'), 'не каталог — отказ')
  const catalog = (await api('POST', '/api/admin/plugins/catalogs', { url: `${here}/p/catalog.json` })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/catalogs/${catalog.id}`))
  shaped(catalog, 'id url name error official', 'каталог')
  const builtIn = (await api('GET', '/api/admin/plugins/catalogs')).json.find(c => c.official)
  need(!catalog.official && (!builtIn || (await refused('DELETE', `/api/admin/plugins/catalogs/${builtIn.id}`)).includes('встроен')), 'встроенный каталог не отключить')
  const next = (await get('/api/admin/plugins/available')).find(a => a.key === p.key)
  shaped(next, 'key name description author version url sha256 catalog installed icon screenshots links readme changelog license access provides hosts categories sizeBytes updatedAt', 'доступный плагин')
  need(next.version === '1.10.0' && next.installed === '1.0.0' && next.catalog === `Каталог ${tag}` && next.url === `${here}/p/two.wasm`, 'в каталоге видна последняя версия')
  p = (await get('/api/admin/plugins')).find(x => x.id === p.id)
  need(p.update === '1.10.0' && p.version === '1.0.0', 'об обновлении сказано, но само оно не ставится')
  const newer = (await api('POST', '/api/admin/plugins/inspect', { url: next.url, sha256: next.sha256 })).json
  need(newer.replaces === '1.0.0' && newer.newHosts.join() === '*.films.example' && (await get('/api/admin/plugins')).find(x => x.id === p.id).version === '1.0.0', 'новые адреса показаны, до согласия работает прежняя версия')
  p = await install(newer)
  need(p.version === '1.10.0' && p.enabled && p.home && p.values.sort === 'old' && p.hasSecrets.length === 1 && p.update === null, 'обновлён, настройки остались')
  need((await source()).priority === 3 && !(await source()).pausedUntil && (await test(p.id, 'пристань')).ok && seen.logins === 2, 'порядок и сессия — тоже')
  // ─── Страница раздачи: говорит об озвучке и файлах, но верят сначала самому файлу ───
  const pier = sql(`INSERT INTO titles (kind, title, original_title, sort_title, year) VALUES ('series', :'name', :'name', 'demo pier', 2024) RETURNING id;`, { name: `Demo Pier ${tag}` }).split('\n')[0]
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id: pier }) })
  sql(`INSERT INTO seasons (title_id, number) VALUES (:'id', 1); INSERT INTO episodes (title_id, season, number) SELECT :'id', 1, n FROM generate_series(1, 2) n;`, { id: pier })
  const from = (await source()).name
  mute = true
  const look = async () => {
    await get(`/api/titles/${pier}/releases?season=1`)
    const r = await fetch(`${base}/api/titles/${pier}/releases/look?season=1`, { headers: { cookie, accept: 'text/event-stream' } })
    return [...(await r.text()).matchAll(/^event: ?items\r?\ndata: ?(.*)$/gm)].flatMap(m => JSON.parse(m[1]).items).filter(i => i.indexer === from)
  }
  const rows = await look()
  mute = false
  const told = rows.find(r => r.title.includes('1080p'))
  need(told && !told.inside && told.langs.join() === 'ru' && told.studios.includes('Причальная') && told.subs.includes('en') && told.episodes.to === 2, 'страница раздачи рассказала об озвучке и сериях без файла .torrent')
  const real = rows.find(r => r.inside)
  need(real && real.height === 720 && real.inside.height === 720, `файл важнее страницы и названия: ${real?.height}p`)
  const read = seen.pages.length
  await look()
  need(read === 2 && seen.pages.length === 2, 'второй раз страницу не читают')

  await change(p.id, { values: { key: `${SECRET}-новый` } })
  await test(p.id, 'пристань')
  need(seen.logins === 2 && (await get('/api/admin/plugins')).find(x => x.id === p.id).lastError.includes('вход не удался'), 'сменили ключ — прежняя сессия забыта')
  await change(p.id, { enabled: false })
  need(!await source() && !await shelf(viewer), 'выключен — исчезли и источник, и полка')
  const stored = sql(`SELECT coalesce(secrets, '') || settings || coalesce(cookies, '') FROM plugins WHERE id = :'id';`, { id: p.id })
  need(stored.includes('v1.') && !stored.includes(SECRET), 'в базе секрет зашифрован')
  need((await viewer('GET', '/api/admin/plugins')).status === 403 && (await loader('POST', '/api/admin/plugins/inspect', {})).status === 403, 'плагины — только для админа')

  // ─── Вход по форме ───
  const config = { rows: '.row', delayMs: 0, login: '#login', auth: { url: `${here}/login`, fields: { user: '{username}', pass: '{password}' }, check: '.out' }, fields: { title: { select: 'a' }, link: { select: 'a', attr: 'href' }, size: { select: 'b' } } }
  const draft = { kind: 'html', url: `${here}/find?q={q}`, config, username: 'anna' }
  const tryOut = async body => await api('POST', '/api/admin/indexers/preview', { q: 'pier', ...body })
  const wrong = await tryOut({ ...draft, password: 'не тот' })
  need(!wrong.json.ok && wrong.json.error.includes('вход не удался'), 'неверный пароль — понятная ошибка')
  const right = await tryOut({ ...draft, password: PASSWORD })
  need(right.json.ok && right.json.items.length === 1 && right.json.sample.includes('•••') && !right.text.includes(PASSWORD) && !right.text.includes(session), 'правила проверены до сохранения, пароль и сессия в ответе закрыты')
  const kept = await api('POST', '/api/admin/indexers', { ...draft, password: PASSWORD, name: `Вход ${tag}` })
  const lock = kept.json
  undo.unshift(() => api('DELETE', `/api/admin/indexers/${lock.id}`))
  need(lock.hasLogin === true && lock.kind === 'html' && lock.pluginId === null && !kept.text.includes(PASSWORD) && !kept.text.includes('anna'), 'логин сохранён, но не показан')
  const count = seen.logins
  const entered = (await get(`/api/releases?q=${encodeURIComponent('demo pier')}`)).items.find(i => i.indexer === lock.name)
  need(entered && seen.logins === count + 1, 'источник вошёл сам')
  session = 'сайт опять забыл'
  need((await api('POST', '/api/downloads/inspect', { source: entered.source })).json.files.length === 1 && seen.logins === count + 2, 'сессия кончилась — вошёл заново и отдал файл')
  need((await tryOut({ id: lock.id, config, url: draft.url, kind: 'html' })).json.ok && seen.logins === count + 2, 'проверка сохранённого идёт под его же сессией')
  const row = sql(`SELECT username || password || session FROM indexers WHERE id = :'id';`, { id: lock.id })
  need(row.split('v1.').length === 4 && !row.includes('anna') && !row.includes(PASSWORD), 'в базе имя, пароль и сессия зашифрованы')
  need((await api('PATCH', `/api/admin/indexers/${lock.id}`, { priority: 9 })).json.hasLogin && !(await api('PATCH', `/api/admin/indexers/${lock.id}`, { username: '', password: '' })).json.hasLogin, 'пустые строки стирают логин')
  need(!(await api('POST', `/api/admin/indexers/${lock.id}/test`)).json.ok && seen.logins === count + 2, 'без логина не входит')

  // ─── Настоящие примеры ───
  // Этот фильм есть на полках и у примера, и у плагина по договору 1
  sql(`UPDATE titles SET tmdb_id = 10378, kind = 'movie' WHERE id = :'id';`, { id: film.id })
  undo.unshift(async () => { sql(`UPDATE titles SET kind = 'series' WHERE id = :'id';`, { id: film.id }) })
  const dir = join(root, 'examples/plugins')
  const built = spawnSync('cargo', ['+stable', 'build', '-q', '--release', '--target', 'wasm32-unknown-unknown'], { cwd: dir, encoding: 'utf8' })
  if (built.status !== 0) {
    if (!/wasm32-unknown-unknown|toolchain/.test(built.stderr ?? '')) throw new Error(`примеры не собрались: ${built.stderr ?? built.error}`)
    console.log('⚠ ПРОПУЩЕНО: у stable нет цели wasm32-unknown-unknown, настоящие примеры не проверены (rustup target add wasm32-unknown-unknown)')
  } else {
    const real = {}
    for (const [file, key] of [['archive', 'internet-archive'], ['blender', 'blender-films'], ['ntfy', 'ntfy']]) {
      if ((await get('/api/admin/plugins')).some(x => x.key === key)) { console.log(`⚠ ПРОПУЩЕНО: плагин ${key} уже установлен, проверка его не трогает`); continue }
      const wasm = join(dir, `target/wasm32-unknown-unknown/release/${file}.wasm`)
      real[file] = await install(await upload(readFileSync(wasm)))
      undo.unshift(() => api('DELETE', `/api/admin/plugins/${real[file].id}`))
      need(real[file].key === key && !real[file].enabled, `пример ${file} собран и поставлен файлом (${Math.round(readFileSync(wasm).length / 1024)} КБ)`)
    }
    const all = () => get('/api/admin/plugins')
    if (real.blender) {
      await change(real.blender.id, { enabled: true, values: { title: `Открытое ${tag}` } })
      const open = (await get('/api/explore')).shelves.find(x => x.id === 'plugin-blender-films-films')
      need(open?.title === `Открытое ${tag}` && open.items.some(i => i.titleId === film.id), 'blender: полка на месте, её название — из настройки')
    }
    if (real.ntfy) {
      await refused('PATCH', `/api/admin/plugins/${real.ntfy.id}`, { enabled: true })
      // «Только неполадки»: заявку пример пропускает и наружу ничего не шлёт
      await change(real.ntfy.id, { enabled: true, values: { topic: `check-${tag}`, problems: true } })
      const wish = sql(`INSERT INTO titles (kind, title, search_names, year) VALUES ('movie', 'Demo Wish ${tag}', '{demo wish ${tag}}', 2024) RETURNING id;`)
      undo.unshift(() => api('DELETE', `/api/admin/titles/${wish}`))
      need((await viewer('POST', '/api/requests', { titleId: wish })).status < 300, 'заявка подана')
      need(await until(async () => (await all()).find(x => x.id === real.ntfy.id && x.lastOkAt), 10_000, 'событие для ntfy'), 'ntfy: событие получено и обработано')
      await change(real.ntfy.id, { enabled: false })
    }
    if (real.archive) {
      // Без интернета проверяется весь путь, кроме ответа сайта
      need((await change(real.archive.id, { enabled: true })).enabled && (await get('/api/admin/indexers')).some(i => i.pluginId === real.archive.id), 'archive: включён и стоит среди источников; сам поиск требует интернета')
      await change(real.archive.id, { enabled: false })
    }
  }

  // ─── Плагин, собранный по договору 1 ───
  const V1 = '699fcfa' // Последний коммит с набором договора 1: плагины, собранные им, обязаны работать всегда
  const [past, git] = [join(dir, 'target/v1'), join(realpathSync(dir), '../..')]
  const archive = spawnSync('git', ['-C', git, 'archive', `${V1}:crates/plugin`, '--prefix=crates/plugin/'], { maxBuffer: 32 << 20 })
  if (built.status !== 0 || archive.status !== 0) console.log(`⚠ ПРОПУЩЕНО: старый плагин не собрать — нужны история git (${V1}) и цель wasm32-unknown-unknown`)
  else {
    mkdirSync(join(past, 'old/src'), { recursive: true })
    execFileSync('tar', ['-x', '-C', past], { input: archive.stdout })
    writeFileSync(join(past, 'Cargo.toml'), '[workspace]\nresolver = "3"\nmembers = ["crates/plugin", "old"]\n[workspace.package]\nversion = "1.0.0"\nedition = "2024"\nlicense = "PolyForm-Noncommercial-1.0.0"\npublish = false\n[profile.release]\npanic = "abort"\n')
    writeFileSync(join(past, 'old/Cargo.toml'), '[package]\nname = "old"\nversion = "1.0.0"\nedition = "2024"\n[lib]\ncrate-type = ["cdylib"]\n[dependencies]\ndalycinema-plugin = { path = "../crates/plugin" }\n')
    writeFileSync(join(past, 'old/src/lib.rs'), OLD)
    execFileSync('cargo', ['+stable', 'build', '-q', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'old'], { cwd: past, env: { ...process.env, OLD_SITE: `127.0.0.1:${site}`, OLD_KEY: `old-${tag}` } })
    const veteran = await install(await upload(readFileSync(join(past, 'target/wasm32-unknown-unknown/release/old.wasm'))))
    undo.unshift(() => api('DELETE', `/api/admin/plugins/${veteran.id}`))
    session = 'сайт ещё не видел этого плагина'
    const logins = seen.logins
    await change(veteran.id, { enabled: true, home: true, values: { user: 'anna', pass: PASSWORD } })
    need(sql(`SELECT abi FROM plugins WHERE id = :'id';`, { id: veteran.id }) === '1', 'поставлен плагин, собранный прежним набором по договору 1')
    const got = (await get(`/api/releases?q=${encodeURIComponent(`Demo Pier ${tag}`)}`)).items.find(r => r.indexer === 'Старый')
    need(got?.sizeBytes === 1.5 * 2 ** 30 && seen.logins === logins + 1, 'договор 1: поиск со входом по форме, cookie и разбором страницы')
    need((await api('POST', '/api/downloads/inspect', { source: got.source })).json.files.length === 1 && seen.logins === logins + 1, 'договор 1: ссылку на раздачу плагин отдал, файл скачан под тем же входом')
    const tried = (await api('POST', `/api/admin/plugins/${veteran.id}/test`, { q: 'маяк' })).json
    need(tried.ok && tried.items.length > 0, 'договор 1: «Проверить» работает')
    const shelf = (await get('/api/explore')).shelves.find(x => x.id === `plugin-old-${tag}-one`)
    need(shelf?.title === 'Вызов 1' && shelf.items.some(i => i.titleId === film.id), 'договор 1: полка и память между вызовами')
  }
  await sleep(300)
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(e => { failed = true; console.error('✗ уборка:', e.message) })
rmSync(tmp, { recursive: true })
process.exit(failed ? 1 : 0)
