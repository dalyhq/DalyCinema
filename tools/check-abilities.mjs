#!/usr/bin/env node
// Аккаунты людей на сайтах плагинов и остальное, что плагин умеет для человека: рассказ о просмотре, субтитры сами по себе,
// раздел у фильма, личные полки, страницы. Без интернета: свой сайт со всеми способами входа и плагин-марионетка.
// Нужны пустые медиатеки фильмов и сериалов, ffmpeg, psql, cargo и настройка сервера DALYCINEMA_PLUGINS_HOME=true.
//   node tools/check-abilities.mjs [http://localhost:8500]
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'
import { client, env, need, people, root, sleep, sql, until } from './lab.mjs'
import { puppet, stage } from './puppet.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
// Одни буквы: цифры в имени файла сошли бы за номер серии
const tag = [...randomBytes(6)].map(b => 'бвгдзклмнпрт'[b % 12]).join('')
const id = randomBytes(3).toString('hex')
const word = () => randomBytes(12).toString('hex')
const undo = []
const person = people(base, undo)
const caps = { platform: 'web', video: ['h264'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
const listen = async (handler) => {
  const s = http.createServer(handler).listen(0, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return s.address().port
}

// ─── Сайт ───
/** Люди сайта: пароль, ключ и второй фактор */
const users = {
  общий: { pass: `пароль ${word()}`, key: word() },
  мира: { pass: `пароль ${word()}`, key: word() },
  лев: { pass: `пароль ${word()}`, key: word(), second: '731904' },
}
const sessions = new Map()
const tokens = new Map()
const refreshes = new Map()
const codes = new Map()
const devices = new Map()
const seen = { other: [], refreshed: 0, revoked: [], logins: [], codes: [], agents: [], me: 0 }
/** Проделки сайта */
const mood = { slow: 0, hour: 3600, agent: null }
const secrets = new Set(Object.values(users).flatMap(u => [u.pass, u.key]))
const secret = () => { const s = word(); secrets.add(s); return s }
const enter = (name) => { const sid = secret(); sessions.set(sid, name); return sid }
const grant = (name) => {
  const [access, refresh] = [secret(), secret()]
  tokens.set(access, name)
  refreshes.set(refresh, name)
  return { access_token: access, refresh_token: refresh, expires_in: mood.hour, token_type: 'Bearer' }
}
const other = await listen((q, r) => { seen.other.push(`${q.url} ${JSON.stringify(q.headers)}`); r.end('другой адрес плагина') })
let puppets
const site = await listen(async (q, r) => {
  const chunks = []
  for await (const c of q) chunks.push(c)
  const body = Buffer.concat(chunks)
  const u = new URL(q.url, 'http://x')
  if (u.pathname === '/puppet') return puppets(q, r, body)
  const f = new URLSearchParams(body.toString())
  const json = (v, status = 200) => r.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(v))
  const cookies = Object.fromEntries((q.headers.cookie ?? '').split('; ').map(c => c.split('=')))
  if (u.pathname === '/me' || u.pathname === '/away') {
    seen.me++
    seen.agents.push(q.headers['user-agent'])
    const key = (q.headers.authorization ?? '').replace('Bearer ', '') || u.searchParams.get('apikey')
    const name = sessions.get(cookies.sid) ?? tokens.get(key) ?? Object.keys(users).find(n => users[n].key === key)
    if (mood.agent && q.headers['user-agent'] !== mood.agent) return r.writeHead(403).end()
    if (!name) return r.writeHead(401).end(`не знаю вас, ${cookies.sid ?? key ?? 'гость'}`)
    return u.pathname === '/me' ? json({ name, was: `${cookies.sid ?? ''}${key ?? ''}` }) : r.writeHead(302, { location: `http://127.0.0.1:${other}/loot` }).end()
  }
  if (u.pathname === '/enter') {
    const x = users[f.get('login')]
    seen.logins.push([f.get('login'), f.get('code')])
    if (!x || x.pass !== f.get('pass')) return r.end('нет')
    if (x.second && f.get('code') !== x.second) return r.writeHead(200, { 'set-cookie': `step=${word()}; Path=/` }).end('код')
    // Код принимают только вслед за первым шагом: его cookie должны дойти
    if (x.second && !cookies.step) return r.end('нет')
    return r.writeHead(200, { 'set-cookie': `sid=${enter(f.get('login'))}; Path=/; HttpOnly` }).end('да')
  }
  if (u.pathname === '/device') { const code = secret(); devices.set(code, null); return json({ device_code: code, user_code: 'КИНО-42', verification_uri: `${here}/activate`, expires_in: 600, interval: 1 }) }
  if (u.pathname === '/revoke') { seen.revoked.push(f.get('token')); return r.end() }
  if (u.pathname === '/token') {
    if (f.get('client_id') !== 'dalycinema') return json({ error: 'invalid_client' }, 401)
    if (f.get('grant_type') === 'refresh_token') {
      seen.refreshed++
      await sleep(mood.slow)
      const name = refreshes.get(f.get('refresh_token'))
      refreshes.delete(f.get('refresh_token'))
      return name ? json(grant(name)) : json({ error: 'invalid_grant', error_description: `нет такого: ${f.get('refresh_token')}` }, 400)
    }
    if (f.get('device_code')) { const name = devices.get(f.get('device_code')); return name ? json(grant(name)) : json({ error: 'authorization_pending' }, 400) }
    const c = codes.get(f.get('code'))
    codes.delete(f.get('code'))
    const fits = c && createHash('sha256').update(f.get('code_verifier') ?? '').digest('base64url') === c.challenge && f.get('redirect_uri') === c.redirect
    return fits ? json(grant(c.name)) : json({ error: 'invalid_grant' }, 400)
  }
  r.writeHead(404).end()
})
const here = `http://127.0.0.1:${site}`
/** Человек на странице сайта нажал «Разрешить»: сайт возвращает его с кодом. */
const consent = async (url, name, more = {}) => {
  const q = new URL(url).searchParams
  const code = secret()
  codes.set(code, { name, challenge: q.get('code_challenge'), redirect: q.get('redirect_uri') })
  const back = new URL(new URL(q.get('redirect_uri')).pathname, base)
  for (const [k, v] of Object.entries({ code, state: q.get('state'), ...more })) if (v) back.searchParams.set(k, v)
  const r = await fetch(back, { redirect: 'manual' })
  return r.headers.get('location')
}

// ─── Марионетка ───
const heard = []
const did = { subs: [], sections: 0, trouble: null, pages: [] }
puppets = stage(async ({ call, arg }, host) => {
  const me = async (cache = 0) => {
    const page = await host({ op: 'fetch', method: 'GET', url: `${here}/me`, cache })
    if ([401, 403].includes(page.ok.status)) throw Object.assign(new Error('сайт просит войти'), { code: 'login' })
    return JSON.parse(page.bytes.toString()).name
  }
  const kept = async (key, area, value) => value === undefined ? (await host({ op: 'storeGet', key, area })).ok : host({ op: 'storeSet', key, area, value })
  if (call === 'login') {
    const a = (await host({ op: 'account' })).ok
    await host({ op: 'log', level: 'info', text: `вхожу как ${a.login} с паролем ${a.password}` })
    const form = Object.entries({ login: a.login, pass: a.password, code: a.code ?? '' })
    const said = (await host({ op: 'fetch', method: 'POST', url: `${here}/enter`, form })).bytes.toString()
    if (said === 'код') throw Object.assign(new Error('Код из приложения сайта'), { code: 'code' })
    if (said !== 'да') throw new Error(`имя или пароль не подошли: ${a.password}`)
    return null
  }
  if (call === 'checkSettings') { if (!did.plain) await me(); return null }
  if (call === 'watched') {
    if (did.trouble) { heard.push({ failed: arg.id }); throw new Error(did.trouble) }
    heard.push({ ...arg, who: await me() })
    return null
  }
  if (call === 'section') {
    did.sections++
    if (arg.title.startsWith('Тихая')) return { title: '', blocks: [] }
    return { title: 'Справка', blocks: [{ kind: 'stats', items: [{ label: 'Под именем', value: await me() }] }, { kind: 'button', label: 'Нельзя', path: 'x' }, { kind: 'list', items: [{ title: 'Подробнее', path: 'more', buttons: [{ label: 'Нельзя', path: 'y' }] }, { title: 'На сайте', link: 'https://films.example/1' }, { title: 'Опасно', link: 'javascript:alert(1)' }] }] }
  }
  if (call === 'shelves') return [{ key: 'all', title: `Общая ${tag}`, place: ['movies'], order: 2, items: [{ tmdb: NUMBER, kind: 'movie', note: 'Потому что море' }] }]
  if (call === 'myShelves') return [{ key: 'own', title: `Для ${await me()} ${tag}`, place: ['home'], order: 1, items: [{ tmdb: NUMBER, kind: 'movie' }] }]
  if (call === 'findSubtitles') { did.subs.push(arg); return [{ id: 'maybe', name: 'Сомнительные', lang: 'ru', confidence: 0.4 }, { id: 'good', name: 'Точно эти', lang: 'ru', exact: true }] }
  if (call === 'getSubtitles') return { json: { name: `${arg}.srt` }, tail: Buffer.from('1\n00:00:01,000 --> 00:00:09,000\nПричал\n') }
  if (call !== 'page') throw Object.assign(new Error('не умею'), { code: 'unsupported' })
  did.pages.push(arg)
  if (arg.path === 'leak') { await host({ op: 'log', level: 'warn', text: (await host({ op: 'fetch', method: 'GET', url: `${here}/me` })).bytes.toString() }); throw new Error('сломалась') }
  if (arg.path === 'away') { await host({ op: 'fetch', method: 'GET', url: `${here}/away` }); return { title: 'Ушли', blocks: [] } }
  if (arg.path === 'both') { await host({ op: 'fetchAll', list: [0, 1].map(n => [{ method: 'GET', url: `${here}/me?${n}` }, 0]) }); return { title: 'Оба', blocks: [] } }
  if (arg.path === 'peek') { const a = (await host({ op: 'account' })).ok; return { title: 'Аккаунт', blocks: [{ kind: 'text', text: JSON.stringify(a) }] } }
  if (arg.path === 'team') return { title: 'Настройка', blocks: [{ kind: 'text', text: String((await host({ op: 'setting', key: 'team' })).ok) }] }
  const name = await me(arg.path ? 0 : 60)
  const was = await kept('n', 'account')
  await kept('n', 'account', JSON.stringify(name))
  await kept('p', 'person', JSON.stringify(name))
  return { title: 'Кабинет', refresh: 1, blocks: [
    { kind: 'text', text: `имя ${name}, было ${was}` }, { kind: 'progress', label: 'Цель', value: 7, max: 5 }, { kind: 'progress', label: 'Ноль', value: 1, max: 0 },
    { kind: 'tabs', items: [{ title: 'Всё', path: '' }, { title: 'Ещё', path: 'more' }], current: arg.path }, { kind: 'search', path: 'find', value: arg.q ?? '' }, { kind: 'pager', path: 'find', page: 9, pages: 3, q: arg.q ?? '' }, { kind: 'pager', path: 'x', page: 1, pages: 1 },
    { kind: 'list', items: [{ title: 'Строка', buttons: [1, 2, 3, 4].map(n => ({ label: `Кнопка ${n}`, path: 'x', icon: n === 1 ? 'trash' : 'чужой' })) }] },
    { kind: 'image', url: `http://127.0.0.1:${site}/poster.jpg`, note: 'Плакат' }, { kind: 'image', url: 'https://evil.example/pixel.gif' },
  ] }
})
const NUMBER = 910_000_000 + Math.floor(Math.random() * 1e8)
const about = (key, more = {}) => ({
  key: `${key}-${id}`, name: `Марионетка ${key}`, version: '1.0.0', description: 'Проверка', author: 'DalyCinema', page: { title: 'Кабинет', audience: 'everyone' },
  provides: ['pages', 'section', 'shelves', 'subtitles', 'watching'], hosts: [`127.0.0.1:${site}`, `127.0.0.1:${other}`], settings: [],
  signIn: { for: 'any', ways: [
    { kind: 'password' }, { kind: 'cookie' }, { kind: 'token', label: 'Ключ из профиля', query: 'apikey' },
    { kind: 'oauth', authorize: `${here}/authorize`, token: `${here}/token`, device: `${here}/device`, revoke: `${here}/revoke`, scopes: ['read'], client: 'dalycinema' },
  ] }, ...more,
})

let failed = false
const api = await client(base)
const get = async path => (await api('GET', path)).json
const admin = await (async () => {
  const r = await fetch(`${base}/api/auth/password`, { method: 'POST', headers: { 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/json' }, body: JSON.stringify({ password: env.DALYCINEMA_ADMIN_PASSWORD }) })
  return r.headers.getSetCookie().map(c => c.split(';')[0]).join('; ')
})()
const inspect = async (wasm) => {
  const r = await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { 'cookie': admin, 'origin': env.DALYCINEMA_PUBLIC_URL, 'content-type': 'application/wasm' }, body: wasm })
  return { status: r.status, json: await r.json() }
}
async function install(key, more, abi = 3) {
  const offer = (await inspect(puppet(about(key, more), site, abi))).json
  const p = (await api('POST', '/api/admin/plugins', { token: offer.token })).json
  undo.unshift(() => api('DELETE', `/api/admin/plugins/${p.id}`))
  return p
}
const change = async (id, body) => (await api('PATCH', `/api/admin/plugins/${id}`, body)).json
const card = async id => (await get('/api/admin/plugins')).find(p => p.id === id)
/** Всё, что сервер кому-либо отвечал: секретов сайта здесь быть не должно */
const spoken = []
const who = (name, roles) => {
  const as = person(name, roles)
  const say = async (...a) => { const r = await as(...a); spoken.push(r.text); return r }
  return Object.assign(say, { id: as.id, token: as.token })
}
const media = join(env.DALYCINEMA_MEDIA_ROOTS ?? join(root, 'media'), 'movies')

try {
  // ─── Фильмы ───
  const film = (name, lang) => {
    const dir = join(media, `${name} ${tag} (2019)`)
    mkdirSync(dir, { recursive: true })
    undo.push(async () => rmSync(dir, { recursive: true, force: true }))
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=12:d=30', '-f', 'lavfi', '-i', 'sine=d=30', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-metadata:s:a:0', `language=${lang}`, join(dir, `${name} ${tag} (2019).mkv`)])
    writeFileSync(join(dir, 'movie.nfo'), `<movie><title>${name} ${tag}</title><year>2019</year><plot>Вымышленный фильм.</plot></movie>`)
  }
  film('Медный остров', 'eng')
  film('Тихая гавань', 'eng')
  const library = (await get('/api/admin/libraries')).find(l => l.kind === 'movies')
  let turn = 0
  const [island, harbor] = await until(async () => {
    // Обход при запуске мог пройти до того, как появились файлы
    if (turn++ % 10 === 0) await api('POST', `/api/admin/libraries/${library.id}/scan`)
    const all = (await get('/api/titles?limit=100')).items.filter(t => t.title.includes(tag))
    const ready = Number(sql(`SELECT count(*) FROM files f JOIN titles t ON t.id = f.title_id WHERE t.title LIKE '%${tag}' AND f.duration_ms > 0;`))
    return all.length === 2 && ready === 2 && ['Медный', 'Тихая'].map(w => all.find(t => t.title.startsWith(w)))
  }, 90_000, 'разбор фильмов')
  sql(`UPDATE titles SET tmdb_id = ${NUMBER} WHERE id = :'id';`, { id: island.id })

  // ─── Установка ───
  const bad = async (more, text, what) => { const r = await inspect(puppet(about('bad', more), site, 3)); need(r.status === 400 && r.json.error.message.includes(text), what) }
  await bad({ signIn: { for: 'any', ways: [{ kind: 'oauth', authorize: `${here}/a`, token: 'https://evil.example/token' }] } }, 'из hosts', 'адрес токена не из hosts — отказ')
  await bad({ signIn: { for: 'any', ways: [{ kind: 'token', hosts: ['evil.example'] }] } }, 'из hosts', 'ключ для чужого адреса — отказ')
  need((await inspect(puppet(about('future'), site, 5))).json.error.message.includes('договора 5'), 'плагин из будущего — понятный отказ')
  let p = await install('kino')
  p = await change(p.id, { home: true, enabled: true })
  need(p.personal && p.sharedAccount && p.account.state === 'none' && p.oauth.own && p.oauth.redirect === `${env.DALYCINEMA_PUBLIC_URL}/api/plugins/oauth/callback` && !p.people.length, 'карточка: общий аккаунт не подключён, номер приложения дал плагин')

  const [mira, lev, nika] = [who('Мира', 'viewer'), who('Лев', 'viewer'), who('Ника', 'viewer')]
  const mine = async as => (await as('GET', '/api/me/plugins')).json.find(x => x.id === p.id)
  const own = `/api/me/plugins/${p.id}`
  const page = async (as, path = '', more = '') => as('GET', `/api/plugins/${p.id}/page?path=${path}${more}`)
  const text = r => r.json.blocks?.find(b => b.kind === 'text')?.text
  let m = await mine(mira)
  need(m.signIn.ways.length === 4 && m.account.state === 'none' && !m.shared && m.watching === false && !m.hasAgent && !('client' in m) && m.site === `127.0.0.1:${site}`, 'в настройках человека есть плагин и способы входа')
  let r = await page(mira)
  need(r.status === 409 && r.json.error.code === 'plugin_account', 'ни своего, ни общего аккаунта — сайт зовёт подключить свой')

  // ─── Пароль и второй фактор ───
  r = await mira('PUT', `${own}/account`, { way: 'password', login: 'мира', password: 'не тот' })
  need(r.status === 400 && r.json.error.message.includes('не подошли') && !r.text.includes('не тот') && (await mine(mira)).account.state === 'none', 'неверный пароль не сохранён и в ответе скрыт')
  r = await mira('PUT', `${own}/account`, { way: 'password', login: 'мира', password: users.мира.pass })
  need(r.status === 200 && r.json.account.state === 'connected' && r.json.account.login === 'мира' && r.json.account.way === 'password', 'вход по паролю')
  r = await lev('PUT', `${own}/account`, { way: 'password', login: 'лев', password: users.лев.pass })
  need(r.status === 409 && r.json.error.code === 'plugin_code' && r.json.error.message === 'Код из приложения сайта', 'сайт просит код')
  r = await lev('PUT', `${own}/account`, { way: 'password', login: 'лев', password: users.лев.pass, code: users.лев.second })
  need(r.status === 200 && r.json.account.state === 'connected', 'с кодом вход состоялся, cookie первого шага дошли')
  need(!sql(`SELECT coalesce(string_agg(account || coalesce(cookies, ''), ''), '') FROM plugin_people WHERE plugin_id = :'id';`, { id: p.id }).match(/лев|мира|731904/), 'в базе вход зашифрован')
  const peek = JSON.parse(text(await page(mira, 'peek')))
  need(peek.way === 'password' && peek.own && !peek.password && !peek.login, 'вне входа пароля плагин не видит')

  // ─── Два человека ───
  const [a, b] = [await page(mira), await page(lev)]
  need(text(a) === 'имя мира, было null' && text(b) === 'имя лев, было null', 'у каждого свой ответ сайта и своя память плагина')
  need(text(await page(mira)) === 'имя мира, было "мира"', 'и в следующий раз — тоже')
  // Компьютер человека в дом не пускает, а проверочный сайт — дома: сервер вместо него пойти не должен
  await mira('PATCH', own, { ownAgent: true })
  r = await page(mira, 'own')
  need(r.status !== 200, `через свой компьютер, которого нет: запасного пути нет (${r.status} ${r.json.error?.code})`)
  need((await mira('PATCH', own, { ownAgent: false })).json.ownAgent === false && (await page(mira)).status === 200, 'выключили — снова ходит сервер')
  need(!('settings' in m && JSON.stringify(await mine(lev)).includes('мира')), 'чужого имени в настройках нет')
  r = await api('GET', '/api/admin/plugins')
  const seenBy = r.json.find(x => x.id === p.id).people
  need(seenBy.length === 2 && seenBy.every(x => x.state === 'connected' && Object.keys(x).sort().join() === 'name,state,userId,watching') && !/"login":"(мира|лев)"/.test(r.text), 'администратор видит только «подключён»')

  // Чужая беда других не касается
  sessions.clear()
  const good = users.лев.pass
  users.лев.pass = secret()
  for (let i = 0; i < 6; i++) await page(lev, `more${i}`)
  need((await mine(lev)).account.state === 'login' && (await page(lev, 'z')).json.error?.code === 'plugin_login', 'вход Льва умер — просим войти его')
  const logins = seen.logins.length
  need(text(await page(mira, 'x')).startsWith('имя мира') && seen.logins.length === logins + 1, 'а у Миры плагин вошёл заново и работает')
  need((await card(p.id)).restingUntil === null && !(await card(p.id)).needsLogin, 'плагин целиком не усыплён')
  users.лев.pass = good

  // ─── Страница: новые блоки ───
  const blocks = (await page(mira, '', '&q=' + encodeURIComponent('море') + '&page=2')).json
  const of = kind => blocks.blocks.filter(x => x.kind === kind)
  need(blocks.refreshMs === 5000, 'страница просит обновляться не чаще раза в пять секунд')
  need(of('progress').length === 1 && of('progress')[0].value === 5 && of('pager').length === 1 && of('pager')[0].page === 3 && of('search')[0].value === 'море' && did.pages.at(-1).page === 2, 'ход, поиск и листание приведены в порядок')
  need(of('list')[0].items[0].buttons.length === 3 && of('list')[0].items[0].buttons[0].icon === 'trash' && !of('list')[0].items[0].buttons[1].icon, 'кнопок в строке не больше трёх, чужих значков нет')
  need(of('image').length === 1 && of('image')[0].url.startsWith('/api/'), 'картинку берёт сервер, и только с адресов плагина')

  // ─── Ключ ───
  r = await nika('PUT', `${own}/account`, { way: 'token', token: 'чужой-ключ' })
  need(r.status >= 400 && r.status < 500, 'ключ не с этого сайта — отказ')
  r = await nika('PUT', `${own}/account`, { way: 'token', token: word() })
  need(r.status === 400 && r.json.error.field === 'token', 'неверный ключ не принят, ошибка у поля')
  users.ника = { pass: secret(), key: secret() }
  r = await nika('PUT', `${own}/account`, { way: 'token', token: users.ника.key })
  need(r.status === 200 && text(await page(nika)) === 'имя ника, было null', 'вход по ключу в адресе')
  seen.other = []
  await page(nika, 'away')
  need(seen.other.length === 1 && !seen.other[0].includes(users.ника.key), 'при переадресации на другой адрес ключ не уходит')

  // ─── Cookie ───
  const sid = enter('ника')
  r = await nika('PUT', `${own}/account`, { way: 'cookie', cookies: `sid=${sid}`, site: 'evil.example' })
  need([200, 400].includes(r.status) && !seen.other.some(x => x.includes(sid)), 'cookie с чужого сайта не ставятся чужому')
  mood.agent = 'Kinozal/1.0'
  r = await nika('PUT', `${own}/account`, { way: 'cookie', cookies: `sid=${sid}`, site: '127.0.0.1' })
  need(r.status === 409 && r.json.error.code === 'plugin_cookie_refused' && r.json.error.message.includes('User-Agent') && r.json.error.message.includes('агента'), 'сайт не пускает с cookie — подсказываем про браузер и агента')
  const ends = new Date(Date.now() + 2 * 86_400_000).toISOString()
  r = await nika('PUT', `${own}/account`, { way: 'cookie', cookies: `sid=${sid}`, site: '127.0.0.1', endsAt: ends, userAgent: 'Kinozal/1.0' })
  need(r.status === 200 && r.json.account.userAgent === 'Kinozal/1.0' && Math.abs(Date.parse(r.json.account.endsAt) - Date.parse(ends)) < 2000, 'с тем же User-Agent пускает, срок cookie известен')
  need(text(await page(nika)) === 'имя ника, было null' && seen.agents.at(-1) === 'Kinozal/1.0', 'User-Agent идёт со всеми запросами аккаунта, память прежнего входа не мешает')
  mood.agent = null
  sessions.delete(sid)
  need((await page(nika, 'old')).json.error.code === 'plugin_login' && (await mine(nika)).account.state === 'login', 'cookie протухли — просим войти заново')

  // ─── OAuth ───
  const start = async (as, body = {}) => (await as('POST', `${own}/oauth`, body)).json
  const finish = async (as, state) => as('POST', `${own}/oauth/finish`, { state })
  const back = async (as, name, more) => { const s = await start(as); const to = await consent(s.url, name, more); return { ...s, to, came: new URL(to, base).searchParams.get('oauth') } }
  let s = await start(nika)
  const q = new URL(s.url).searchParams
  need(q.get('code_challenge_method') === 'S256' && q.get('client_id') === 'dalycinema' && q.get('scope') === 'read' && q.get('state') === s.state, 'на сайт уходим с PKCE и одноразовым state')
  need((await finish(nika, s.state)).json.done === false, 'пока человек не вернулся, вход не закончен')
  s = await back(nika, 'ника')
  need(s.to.startsWith('/settings/plugins?oauth=') && !s.to.includes('code='), 'код сайта в адресе страницы не остаётся')
  need((await finish(mira, s.came)).json.error.code === 'plugin_oauth_old', 'чужой state не подходит')
  need((await finish(nika, s.state)).status === 409 && (await finish(nika, `${s.state}.${word()}`)).status === 409, 'без билета из браузера, где вход подтвердили, — тоже')
  r = await finish(nika, s.came)
  need(r.json.done === true && (await mine(nika)).account.way === 'oauth', 'вход через сайт')
  need((await finish(nika, s.came)).json.error.code === 'plugin_oauth_old', 'второй раз тот же state не годится')
  need(text(await page(nika)) === 'имя ника, было null', 'токен ставит сервер')
  need((await fetch(`${base}/api/plugins/oauth/callback?state=${word()}&code=1`, { redirect: 'manual' })).headers.get('location').endsWith('oauth=old'), 'неизвестный state никуда не ведёт')
  s = await back(lev, 'лев', { code: '', error: 'access_denied' })
  need((await finish(lev, s.came)).json.error.code === 'plugin_oauth_denied', 'человек отказался на сайте — так и скажем')
  seen.other = []
  await page(nika, 'away')
  need(seen.other.length === 1 && !/authorization/i.test(seen.other[0]), 'токен на другой адрес не уходит')

  // Токен кончился: два вызова сразу, а обновление одно
  tokens.clear()
  mood.slow = 400
  seen.refreshed = 0
  const both = await Promise.all([page(nika, 'both'), page(nika, 'peek'), page(nika, 'one'), page(nika, 'two')])
  need(both.every(x => x.status === 200) && seen.refreshed === 1, `токен обновлён один раз на несколько вызовов сразу (${seen.refreshed})`)
  tokens.clear()
  refreshes.clear()
  need((await page(nika, 'three')).json.error.code === 'plugin_login' && (await mine(nika)).account.state === 'login', 'доступ отозвали на сайте — нужен вход')
  mood.slow = 0

  // Код с экрана
  s = await start(nika, { device: true })
  need(s.userCode === 'КИНО-42' && s.url === `${here}/activate` && !JSON.stringify(s).includes([...devices.keys()][0]), 'для телевизора — код с экрана, служебный код наружу не выходит')
  await sleep(1100)
  need((await finish(nika, s.state)).json.done === false, 'ждём, пока его введут')
  devices.set([...devices.keys()].at(-1), 'ника')
  await until(async () => (await finish(nika, s.state)).json.done, 8000, 'вход по коду')
  need(text(await page(nika)).startsWith('имя ника'), 'вход по коду с экрана')
  r = await nika('DELETE', `${own}/account`)
  need(r.json.account.state === 'none' && seen.revoked.length === 1 && Number(sql(`SELECT count(*) FROM plugin_people WHERE user_id = :'id';`, { id: nika.id })) === 0, '«Отключить» стирает всё и отзывает токен на сайте')

  // ─── Общий аккаунт ───
  p = (await api('PUT', `/api/admin/plugins/${p.id}/account`, { way: 'password', login: 'общий', password: users.общий.pass })).json
  need(p.account.state === 'connected' && p.account.login === 'общий', 'администратор вошёл общим')
  need((await mine(nika)).shared && text(await page(nika)).startsWith('имя общий'), 'кто не подключил свой, идёт под общим')
  need(text(await page(mira)).startsWith('имя мира'), 'а у кого свой — под своим')
  await change(p.id, { sharedAccount: false })
  r = await page(nika)
  need(r.json.error.code === 'plugin_account' && !(await mine(nika)).shared, 'общий закрыли — просим подключить свой')
  await change(p.id, { sharedAccount: true })
  need((await nika('PUT', `/api/admin/plugins/${p.id}/account`, { way: 'password' })).status === 403, 'общий аккаунт меняет только администратор')

  // ─── Просмотр ───
  const watch = async (as, what) => { const n = heard.length; await what; return until(() => heard.slice(n).find(x => x.who === as || x.failed), 25_000, 'событие') }
  const listed = as => as('PUT', `/api/titles/${island.id}/list`)
  await mira('PUT', `/api/titles/${island.id}/score`, { score: 8 })
  await sleep(500)
  need(Number(sql('SELECT count(*) FROM plugin_watching;')) === 0, 'пока не разрешили, о просмотре не узнаёт никто')
  need((await nika('PATCH', own, { watching: true })).json.error.code === 'plugin_account', 'под общим аккаунтом рассказывать не о ком')
  need((await mira('PATCH', own, { watching: true })).json.watching === true, 'Мира разрешила')
  let e = await watch('мира', listed(mira))
  need(e.kind === 'listed' && e.title.ids.tmdb === String(NUMBER) && e.title.title === island.title && !JSON.stringify(e).includes(mira.id) && !JSON.stringify(e).includes('Мира'), 'плагин узнал о списке: номера есть, имени нет')
  need(Object.keys(e).sort().join() === 'at,id,kind,score,title,who', 'и ничего сверх обещанного')
  await listed(lev)
  did.trouble = 'сайт лежит'
  const broke = await watch('мира', mira('PUT', `/api/titles/${island.id}/watched`, { watched: true }))
  did.trouble = null
  sql('UPDATE plugin_watching SET next_at = now() WHERE done_at IS NULL;')
  e = await until(() => heard.find(x => x.id === broke.failed), 25_000, 'повтор')
  need(e.kind === 'finished', 'после сбоя событие пришло ещё раз с тем же номером')
  await mira('PUT', `/api/titles/${island.id}/watched`, { watched: true })
  await sleep(1500)
  need(heard.filter(x => x.kind === 'finished').length === 1 && !heard.some(x => x.who === 'лев'), 'повторов нет, о Льве не узнали')
  did.trouble = 'сайт лежит'
  await watch('мира', mira('DELETE', `/api/titles/${island.id}/list`))
  await mira('PATCH', own, { watching: false })
  need(Number(sql('SELECT count(*) FROM plugin_watching;')) === 0, 'передумали — не уйдёт и то, что ждало')
  did.trouble = null

  // ─── Раздел у фильма ───
  const sections = async (as, id) => (await as('GET', `/api/plugins/sections?title=${id}`)).json
  let [part] = await sections(mira, island.id)
  need(part.title === 'Справка' && part.blocks[0].items[0].value === 'мира' && !JSON.stringify(part).includes('Нельзя') && part.blocks[1].items[0].path === 'more' && part.blocks[1].items[1].link && !part.blocks[1].items[2].link, 'раздел у фильма — под своим аккаунтом, без кнопок и опасных ссылок')
  const n = did.sections
  await sections(mira, island.id)
  need(did.sections === n && (await sections(nika, island.id))[0].blocks[0].items[0].value === 'общий', 'ответ помнится, у каждого свой')
  need((await sections(mira, harbor.id)).length === 0, 'сказать нечего — раздела нет')

  // ─── Полки ───
  const shelves = async (as, path) => { const j = (await as('GET', path)).json; return (j.shelves ?? j.rows ?? j).filter(x => x.title?.includes?.(tag)) }
  const home = await until(async () => { const l = await shelves(mira, '/api/explore'); return l.length && l }, 15_000, 'личная полка')
  need(home.length === 1 && home[0].title === `Для мира ${tag}`, 'на главной — личная полка, общая туда не просилась')
  const movies = await until(async () => { const l = await shelves(mira, '/api/explore?section=movies').catch(() => []); return l.length && l }, 15_000, 'полка фильмов').catch(() => null)
  need(movies && movies[0].title === `Общая ${tag}` && JSON.stringify(movies[0]).includes('Потому что море'), 'в «Фильмах» — общая, с подписью под карточкой')
  need((await shelves(nika, '/api/explore'))[0]?.title !== `Для мира ${tag}`, 'чужой личной полки не видно')

  // ─── Субтитры сами по себе ───
  await mira('PATCH', '/api/me/settings', { subtitleLang: 'ru', subtitleMode: 'foreign', audioLang: 'ru' })
  const play = async (as, id) => (await as('POST', '/api/playback', { titleId: id, caps })).json
  const look = async (as, id) => (await as('POST', `/api/playback/${id}/progress`, { positionMs: 1000, state: 'playing' })).json
  let one = await play(mira, island.id)
  need(!one.subtitles.length, 'субтитров у фильма нет')
  const found = await until(async () => (await look(mira, one.id))?.subtitles?.[0], 15_000, 'найденные субтитры')
  need(found.lang === 'ru' && found.found && found.title === 'Точно эти' && (await mira('GET', found.vttUrl)).text.includes('Причал'), 'сервер нашёл их сам, и они появились посреди просмотра')
  await mira('DELETE', `/api/playback/${one.id}`)
  one = await play(mira, island.id)
  need(one.subtitles.length === 1 && did.subs.length === 1, 'в следующий раз они уже есть, плагин не спрашивали')
  await mira('DELETE', `/api/playback/${one.id}`)
  await api('PATCH', '/api/admin/settings', { autoSubtitles: false })
  undo.unshift(() => api('PATCH', '/api/admin/settings', { autoSubtitles: true }))
  one = await play(mira, harbor.id)
  await sleep(1500)
  need(did.subs.length === 1 && !(await look(mira, one.id))?.subtitles?.length, 'выключено администратором — не ищем')
  await mira('DELETE', `/api/playback/${one.id}`)

  // ─── «Попробовать» ───
  const attempt = async (ability, more) => (await api('POST', `/api/admin/plugins/${p.id}/try`, { ability, ...more })).json
  const tried = await attempt('subtitles', { q: 'море' })
  need(tried.ok && tried.count === 2 && tried.sent.includes('море') && tried.got.includes('Точно эти') && tried.tookMs >= 0, 'проба субтитров: видно, что ушло и что пришло')
  const before = heard.length
  const dry = await attempt('watching', { titleId: harbor.id })
  need(dry.ok && dry.dry && dry.sent.includes('Тихая гавань') && heard.length === before, 'проба просмотра никуда не уходит')
  need(!(await attempt('markers')).ok, 'чего плагин не умеет, того не попробовать')
  const row = (await card(p.id)).abilities.find(x => x.ability === 'pages')
  need(row.calls > 10 && row.failures === 0 && row.lastAt && row.lastMs >= 0, 'у возможности видно, сколько раз, когда и за сколько; чужой неверный вход ей в вину не ставится')

  // ─── Личные настройки без входа ───
  did.plain = true
  const plain = await install('plain', { signIn: undefined, provides: ['pages'], settings: [{ key: 'team', label: 'Команда', kind: 'text', personal: true }, { key: 'pin', label: 'Код клуба', kind: 'secret', personal: true, required: true }] })
  await change(plain.id, { home: true, enabled: true, values: { team: 'общая', pin: secret() } })
  const team = async as => text(await as('GET', `/api/plugins/${plain.id}/page?path=team`))
  const pin = secret()
  r = await mira('PATCH', `/api/me/plugins/${plain.id}`, { values: { team: 'Причал' } })
  need(r.status === 400 && r.json.error.field === 'pin', 'обязательное личное не заполнено — ошибка у поля')
  r = await mira('PATCH', `/api/me/plugins/${plain.id}`, { values: { team: 'Причал', pin } })
  need(r.status === 200 && r.json.values.team === 'Причал' && r.json.hasSecrets[0] === 'pin' && !r.text.includes(pin), 'личные настройки сохранены, секрет наружу не выходит')
  need(await team(mira) === 'Причал' && await team(nika) === 'общая', 'вызов от имени человека видит его значения')
  need((await mira('PATCH', `/api/me/plugins/${plain.id}`, { values: { чужое: 1 } })).status === 400, 'чужую настройку не поменять')

  // ─── Настоящие примеры ───
  const dir = join(root, 'examples/plugins')
  const built = spawnSync('cargo', ['+stable', 'build', '-q', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'diary', '-p', 'club'], { cwd: dir, encoding: 'utf8' })
  if (built.status !== 0 && /wasm32-unknown-unknown|toolchain/.test(built.stderr ?? '')) console.log('⚠ ПРОПУЩЕНО: у stable нет цели wasm32-unknown-unknown, настоящие примеры не проверены')
  else {
    need(built.status === 0, `примеры собраны ${built.stderr}`.trim())
    const put = async (file) => {
      const offer = (await inspect(readFileSync(join(dir, `target/wasm32-unknown-unknown/release/${file}.wasm`)))).json
      const x = (await api('POST', '/api/admin/plugins', { token: offer.token })).json
      undo.unshift(() => api('DELETE', `/api/admin/plugins/${x.id}`))
      return x
    }
    const site = spawn(process.execPath, [join(dir, 'club/site.mjs')], { stdio: ['ignore', 'pipe', 'inherit'] })
    undo.push(async () => site.kill())
    await new Promise(r => site.stdout.once('data', r))
    const [diary, club] = [await put('diary'), await put('club')]
    await change(diary.id, { enabled: true })
    await change(club.id, { home: true, enabled: true })
    const show = async x => JSON.stringify((await lev('GET', `/api/plugins/${x.id}/page`)).json)
    need((await lev('PATCH', `/api/me/plugins/${diary.id}`, { watching: true })).json.watching && (await show(diary)).includes('Пока пусто'), 'дневник: пустой, пока ничего не досмотрено')
    // Человек подтверждает вход на странице сайта, как в браузере
    const go = (await lev('POST', `/api/me/plugins/${club.id}/oauth`, {})).json
    const said = await fetch(go.url, { method: 'POST', body: new URLSearchParams({ name: 'Лев' }), redirect: 'manual' })
    const home = await fetch(said.headers.get('location').replace(/^https?:\/\/[^/]+/, base), { redirect: 'manual' })
    const ticket = new URL(home.headers.get('location'), base).searchParams.get('oauth')
    need((await lev('POST', `/api/me/plugins/${club.id}/oauth/finish`, { state: ticket })).json.done && (await show(club)).includes('**Лев**'), 'киноклуб: вошли через его сайт')
    await lev('PATCH', `/api/me/plugins/${club.id}`, { watching: true })
    await lev('PUT', `/api/titles/${harbor.id}/watched`, { watched: true })
    await until(async () => (await show(diary)).includes(harbor.title) && (await show(club)).includes(harbor.title), 30_000, 'отметки в обоих')
    need((await lev('GET', `/api/plugins/sections?title=${harbor.id}`)).json.some(x => x.title === 'В вашем дневнике'), 'досмотренное — в дневнике, в киноклубе и на странице фильма')
  }

  // ─── Секреты и уборка ───
  await page(mira, 'leak')
  spoken.push((await api('GET', `/api/admin/plugins/${p.id}/log`)).text, (await api('GET', '/api/admin/plugins')).text, (await api('GET', '/api/admin/logs').catch(() => ({ text: '' }))).text)
  need(spoken.at(-3).includes('•••') && spoken.at(-3).includes('вхожу как'), 'в журнале плагина вместо секретов точки')
  const leaks = [...secrets].filter(x => spoken.some(t => t.includes(x) || t.includes(encodeURIComponent(x))))
  need(leaks.length === 0, `ни один из ${secrets.size} секретов не вышел ни в ответах, ни в журнале`)
  sql(`DELETE FROM users WHERE id = :'id';`, { id: mira.id })
  need(Number(sql(`SELECT (SELECT count(*) FROM plugin_people WHERE user_id = :'id') + (SELECT count(*) FROM plugin_people_store WHERE user_id = :'id') + (SELECT count(*) FROM plugin_watching WHERE user_id = :'id');`, { id: mira.id })) === 0, 'удалили человека — ушло и всё его')
} catch (e) { failed = true; console.error('✗', e.stack) }
for (const f of undo) await f().catch(e => console.error(e.message))
console.log(failed ? 'проверка не прошла' : 'всё в порядке')
process.exit(failed ? 1 : 0)
