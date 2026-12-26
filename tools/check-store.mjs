// Сервер без загрузок, вход гостем и по имени, удаление аккаунта, жалобы, блокировка и отбор слов в чате.
// Обычный сервер уже запущен (iso.sh), второй — с выключенными модулями — проверка поднимает сама на соседнем порту.
//   node tools/check-store.mjs http://localhost:8500 [путь к dalycinema]
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { client, env, need, people, root, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const bin = process.argv[3] ?? join(root, 'target/debug/dalycinema')
const media = env.DALYCINEMA_MEDIA_ROOTS.split(',')[0]
const port = Number(new URL(base).port) + 1
const store = `http://localhost:${port}`
const LOCAL = { login: 'watcher', password: 'только для проверки' }
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-store-'))
const undo = [async () => rmSync(tmp, { recursive: true, force: true })]
const running = new Set()

/** Свой сервер на той же базе. */
async function serve(more) {
  const s = spawn(bin, { cwd: tmp, stdio: 'ignore', env: { ...process.env, ...env, DALYCINEMA_LISTEN: `127.0.0.1:${port}`, DALYCINEMA_PUBLIC_URL: store, DALYCINEMA_DATA_DIR: join(tmp, 'data'), ...more } })
  running.add(s)
  await until(() => fetch(`${store}/api/health`).then(r => r.ok, () => false), 20000, 'второй сервер')
  return async () => { const done = new Promise(r => s.once('exit', r)); s.kill(); await done; running.delete(s) }
}
const post = async (path, body, headers = {}) => {
  const r = await fetch(store + path, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: body && JSON.stringify(body) })
  const text = await r.text()
  return { status: r.status, json: text ? JSON.parse(text) : null, cookie: r.headers.getSetCookie().map(c => c.split(';')[0]).find(c => c.startsWith('dc_session=')) }
}
const bearer = token => async (method, path, body) => {
  const r = await fetch(store + path, { method, headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
  const text = await r.text()
  return { status: r.status, json: text.startsWith('{') || text.startsWith('[') ? JSON.parse(text) : null }
}
/** Место в комнате: всё, что пришло, лежит в `got`. */
async function sit(token, room) {
  const ws = new WebSocket(`${store.replace('http', 'ws')}/api/rooms/${room}/live`, { headers: { authorization: `Bearer ${token}` } })
  const got = []
  const seat = { got, open: true, say: m => ws.send(JSON.stringify(m)), close: () => ws.close(), words: () => got.filter(m => m.type === 'chat').flatMap(m => m.messages).map(m => m.text) }
  ws.onmessage = e => got.push(JSON.parse(e.data))
  ws.onclose = () => { seat.open = false }
  ws.onerror = () => { seat.open = false }
  await until(() => got.some(m => m.type === 'room') || !seat.open, 5000, 'место в комнате')
  return seat
}
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)

try {
  // ─── Обычный сервер: ничего не поменялось ───
  const api = await client(base)
  const person = people(base, undo)
  const { chatWords, cacheLimitGb } = (await api('GET', '/api/admin/settings')).json
  undo.push(() => api('PATCH', '/api/admin/settings', { chatWords, cacheLimitGb }))
  const film = join(media, 'movies/Стеклянный парус (2021)')
  mkdirSync(film, { recursive: true })
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=12:d=20', '-f', 'lavfi', '-i', 'sine=d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', join(film, 'Стеклянный парус (2021).mkv')])
  writeFileSync(join(film, 'movie.nfo'), '<movie><title>Стеклянный парус</title><year>2021</year><plot>Вымышленный фильм.</plot></movie>')
  for (const l of (await api('GET', '/api/admin/libraries')).json) await api('POST', `/api/admin/libraries/${l.id}/scan`)
  const title = await until(async () => (await api('GET', '/api/titles?limit=100')).json.items.find(t => t.title === 'Стеклянный парус')?.id, 40000, 'фильм в каталоге')

  const was = (await api('GET', '/api/auth/methods')).json
  need(was.demo === false && was.local === false, 'без настроек вход гостем и по имени не предлагается')
  for (const how of ['demo', 'local']) need((await fetch(`${base}/api/auth/${how}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(LOCAL) })).status === 404, `и /api/auth/${how} отвечает 404`)
  const owner = (await api('GET', '/api/me')).json
  need(same(owner.features, { anime: true, catalogs: true, downloads: true, requests: true }) && owner.safety, 'загрузки и заявки включены, жалобы есть')
  need(owner.canDelete === false, 'единственный администратор удалить себя не может')
  need((await fetch(`${base}/api/downloads`)).status === 401 && (await api('GET', '/api/downloads')).json, 'загрузки на месте')
  const loader = person('Лев', 'downloader')
  need((await loader('GET', '/api/me')).json.roles.includes('downloader'), 'роль загрузчика действует')

  // Человек, на которого будут похожи гости
  const anya = person('Аня', 'viewer')
  sql(`UPDATE users SET email = 'anya@example.test' WHERE id = :'id';`, { id: anya.id })
  need((await anya('PUT', `/api/titles/${title}/list`)).status < 300, 'у Ани фильм в списке')
  sql(`INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms) VALUES (:'id', :'t', 7000, 20000);`, { id: anya.id, t: title })
  // Файл раздачи, оставшийся от включённых загрузок
  const shelf = sql(`SELECT id FROM libraries WHERE kind = 'movies' LIMIT 1`)
  const ghost = sql(`WITH t AS (INSERT INTO titles (kind, title, year) VALUES ('movie', 'Забытая раздача', 2020) RETURNING id),
      d AS (INSERT INTO downloads (info_hash, name, library_id, state, keep) VALUES (repeat('0', 40), 'Забытая раздача', :'l', 'done', false) RETURNING id)
    INSERT INTO files (library_id, title_id, torrent_id, torrent_index, path, size_bytes, mtime, kind, state) SELECT :'l', t.id, d.id, 0, 'torrent://' || repeat('0', 40) || '/a.mkv', 1, now(), 'video', 'matched' FROM t, d RETURNING title_id;`, { l: shelf })
  undo.unshift(async () => { sql(`DELETE FROM downloads WHERE info_hash = repeat('0', 40); DELETE FROM titles WHERE id = :'id';`, { id: ghost }) })
  const shown = async () => (await anya('GET', '/api/titles?limit=100')).json.items.some(t => t.id === ghost)
  need(await shown(), 'тайтл из раздачи виден')

  // ─── Сервер без загрузок ───
  let calls = 0
  const outer = createServer((_, r) => { calls++; r.end('{}') }).listen(0, '127.0.0.1')
  await once(outer, 'listening')
  undo.unshift(async () => { outer.close() })
  let stop = await serve({ DALYCINEMA_DOWNLOADS: 'false', DALYCINEMA_REQUESTS: 'false', DALYCINEMA_CATALOGS: 'false', DALYCINEMA_ANILIST_URL: `http://127.0.0.1:${outer.address().port}`, DALYCINEMA_DEMO: 'true', DALYCINEMA_DEMO_LIKE: 'anya@example.test', DALYCINEMA_LOCAL_LOGIN: LOCAL.login, DALYCINEMA_LOCAL_PASSWORD: LOCAL.password })
  const pid = [...running][0].pid
  const ports = execFileSync('lsof', ['-nP', '-a', '-p', String(pid), '-iTCP', '-sTCP:LISTEN']).toString().trim().split('\n').slice(1)
  need(ports.length === 1 && ports[0].includes(`:${port}`), 'слушается один порт: торрент-движок не запущен')
  need(!await shown(), 'тайтл из одной раздачи из каталога ушёл')

  const chief = person('Мира', 'admin')
  const boss = bearer(chief.token)
  const nothing = [['GET', '/api/downloads'], ['POST', '/api/downloads'], ['POST', '/api/downloads/inspect'], ['GET', '/api/releases'], ['GET', '/api/releases/live'], ['GET', `/api/titles/${title}/releases`],
    ['GET', `/api/titles/${title}/releases/live`], ['GET', `/api/titles/${title}/follow`], ['PUT', `/api/titles/${title}/follow`], ['POST', `/api/titles/${title}/follow/search`], ['GET', '/api/missing'],
    ['GET', '/api/admin/indexers'], ['POST', '/api/admin/indexers'], ['GET', '/api/admin/profiles'], ['GET', '/api/admin/blocklist'], ['GET', '/api/admin/history'], ['GET', '/api/me/agents'], ['GET', '/api/requests'], ['POST', '/api/requests']]
  const codes = await Promise.all(nothing.map(([m, p]) => boss(m, p, m === 'GET' ? undefined : {})))
  need(codes.every(c => c.status === 404), `раздач, загрузок, слежения, источников и заявок нет: ${nothing.length} маршрутов отвечают 404`)
  need((await boss('GET', '/api/calendar')).status === 200, 'а календарь остался')
  const me = (await boss('GET', '/api/me')).json
  need(same([me.features.downloads, me.features.requests, me.features.catalogs], [false, false, false]) && me.limits.requestsPerWeek === 0 && me.ownAgent === false, 'Me.features говорит об этом, и старым приложениям тоже')
  need(same((await bearer(loader.token)('GET', '/api/me')).json.roles, ['viewer']), 'загрузчик здесь просто зритель')
  need((await boss('GET', '/api/admin/schedule')).json.every(t => t.key !== 'follow'), 'слежения нет в расписании')
  const view = (await boss('GET', '/api/admin/overview')).json
  need((view.setup ?? []).every(s => s.key !== 'source') && (await boss('GET', '/api/admin/system')).json.cache === null, 'обзор об источниках и раздачах молчит')
  need((await boss('GET', '/api/admin/settings')).status === 200 && (await boss('PATCH', '/api/admin/settings', { cacheLimitGb: 21 })).status === 200, 'настройки сохраняются и без движка')
  need((await boss('GET', `/api/titles/${title}`)).json.follow === null, 'в карточке нет слежения')

  // ─── Без внешних каталогов ───
  const shelves = await Promise.all(['all', 'movies', 'series', 'anime'].map(s => boss('GET', `/api/explore?section=${s}`)))
  const cards = shelves.flatMap(r => [...r.json.spotlight, ...r.json.shelves.flatMap(x => x.items)])
  need(shelves.every(r => r.status === 200 && !r.json.enabled && !r.json.brands.length) && cards.every(x => x.titleId), 'на витрине только то, что есть на сервере')
  need((await boss('GET', '/api/discover?q=naruto')).json.items.length === 0, 'поиск чужого не находит')
  need((await Promise.all(['season', 'random', 'schedule', 'import'].map(p => boss('GET', `/api/anime/${p}`)))).every(r => r.status === 404), 'сезонов, расписания и переноса списков нет')
  need(calls === 0, 'к AniList сервер не обратился ни разу')

  // ─── Гости ───
  const ways = (await (await fetch(`${store}/api/auth/methods`)).json())
  need(ways.demo && ways.local, 'вход гостем и по имени предложен')
  need((await post('/api/auth/demo', {}, { origin: 'https://evil.example' })).status === 403, 'чужая страница гостя не заведёт')
  const [g1, g2, g3] = [await post('/api/auth/demo', { name: 'Проверочный телефон', platform: 'ios' }, { 'accept-language': 'en' }), await post('/api/auth/demo'), await post('/api/auth/demo', {}, { origin: store })]
  need([g1, g2, g3].every(g => g.status === 200 && g.json.token && g.cookie), 'гость входит: токен приложению, cookie сайту')
  const [a, b, c] = [g1, g2, g3].map(g => bearer(g.json.token))
  const [ma, mb, mc] = [(await a('GET', '/api/me')).json, (await b('GET', '/api/me')).json, (await c('GET', '/api/me')).json]
  undo.unshift(async () => { sql('DELETE FROM users WHERE guest;') })
  need(new Set([ma.id, mb.id, mc.id]).size === 3 && ma.name.startsWith('Guest ') && mb.name.startsWith('Гость '), 'каждое нажатие — свой человек, имя на его языке')
  const left = new Date(ma.accessUntil) - Date.now()
  need(same(ma.roles, ['viewer']) && left > 23.9 * 3600e3 && left < 24.1 * 3600e3 && ma.canDelete && ma.email === null, 'он зритель на сутки')
  const seen = (await a('GET', '/api/me/devices')).json[0]
  need(seen.name === 'Проверочный телефон' && seen.platform === 'ios', 'устройство названо так, как назвалось')
  need((await (await fetch(`${store}/api/me`, { headers: { cookie: g3.cookie } })).json()).id === mc.id, 'cookie открывает тот же аккаунт')
  // Просроченного уберут в фоне, пока идёт остальное
  sql(`UPDATE users SET access_until = now() - interval '1 second' WHERE id = :'id';`, { id: mc.id })

  const mine = async as => (await as('GET', `/api/titles/${title}`)).json
  need((await mine(a)).inList && Number(sql(`SELECT position_ms FROM watch_state WHERE user_id = :'id'`, { id: ma.id })) === 7000, 'списки и места просмотра — копия образца')
  await a('DELETE', `/api/titles/${title}/list`)
  need(!(await mine(a)).inList && (await mine(b)).inList && (await mine(bearer(anya.token))).inList, 'гость убрал фильм из списка — у другого гостя и у образца он остался')
  const walls = await Promise.all(['/api/friends/search?q=Аня', '/api/playlists/people', '/api/pick/people'].map(p => a('GET', p)))
  need(walls.every(w => w.status === 200 && w.json.length === 0), 'людей сервера гость не видит')
  need((await a('PUT', `/api/friends/${anya.id}`)).status === 404 && (await bearer(anya.token)('PUT', `/api/friends/${ma.id}`)).status === 404, 'дружить гостю и настоящему человеку нельзя')
  need((await bearer(anya.token)('GET', '/api/friends/search?q=Guest')).json.length === 0, 'и люди гостя не найдут')
  need((await a('POST', '/api/stickers?name=x', {})).status === 403, 'свои стикеры гость не загружает')
  need((await a('POST', '/api/playlists', { title: 'Моё', shared: true })).json.shared === false, 'плейлист гостя остаётся его')
  need((await a('GET', '/api/admin/users')).status === 403, 'управление закрыто')
  const his = (await a('POST', '/api/rooms', { titleId: title })).json.id
  need((await bearer(anya.token)('GET', '/api/rooms')).json.length === 0 && (await b('GET', '/api/rooms')).json.length === 0 && (await a('GET', '/api/rooms')).json.length === 1, 'комнату гостя в списке видит он один')
  need((await bearer(anya.token)('GET', `/api/rooms/${his}`)).status === 404 && (await b('GET', `/api/rooms/${his}`)).status === 200, 'по ссылке в неё зайдёт другой гость, но не человек сервера')

  // ─── Вход по имени ───
  const at = ip => ({ 'x-forwarded-for': ip })
  const local = await post('/api/auth/local', { ...LOCAL, name: 'Проверочный планшет', platform: 'ipados' }, at('203.0.113.5'))
  need(local.status === 200 && local.cookie, 'вход по имени и паролю работает')
  const lm = (await bearer(local.json.token)('GET', '/api/me')).json
  undo.unshift(async () => { sql(`DELETE FROM users WHERE id = :'id';`, { id: lm.id }) })
  need(same(lm.roles, ['viewer']) && lm.name === LOCAL.login && !lm.guest, 'это обычный зритель')
  const wrong = await post('/api/auth/local', { login: LOCAL.login, password: 'не тот пароль совсем' }, at('203.0.113.6'))
  need(wrong.status === 401 && wrong.json.error.message === 'Неверное имя или пароль', 'неверный пароль — 401 с понятным текстом')
  const foreign = await post('/api/auth/local', { login: 'someone', password: LOCAL.password }, { ...at('203.0.113.6'), 'accept-language': 'en' })
  need(foreign.status === 401 && foreign.json.error.message === 'Wrong name or password', 'о чужом имени ответ тот же, на языке человека')
  for (let i = 0; i < 3; i++) await post('/api/auth/local', { login: 'x', password: 'y' }, at('203.0.113.6'))
  need((await post('/api/auth/local', LOCAL, at('203.0.113.6'))).status === 429, 'шестая попытка за минуту — 429')
  need(sql(`SELECT count(*) FROM users u WHERE u::text LIKE '%' || :'p' || '%'`, { p: LOCAL.password }) === '0', 'пароля в базе нет')

  // ─── Слова, жалобы, блокировка ───
  const [boris, vera] = [person('Борис', 'viewer'), person('Вера', 'viewer')]
  const [an, bo, ve] = [anya, boris, vera].map(p => bearer(p.token))
  const room = (await an('POST', '/api/rooms', { titleId: title })).json.id
  const seats = [await sit(anya.token, room), await sit(boris.token, room), await sit(vera.token, room)]
  const [sa, sb, sv] = seats
  sb.say({ type: 'chat', text: 'Вот ДЕРЬМО-то, пиздец. shit!' })
  await until(() => sv.words().length, 3000, 'сообщение')
  need(sv.words()[0] === 'Вот ДЕРЬМО-то, ******. ****!' && sb.words()[0] === sv.words()[0], 'слова из списка доходят звёздочками')
  need((await boss('PATCH', '/api/admin/settings', { chatWords: 'дерьмо\n парус ' })).json.chatWords === 'дерьмо\nпарус', 'список правит администратор')
  sb.say({ type: 'chat', text: 'Дерьмо, парус и пиздец; дерьмовый' })
  await until(() => sv.words().length > 1, 3000, 'сообщение')
  need(sv.words()[1] === '******, ***** и пиздец; дерьмовый', 'сравнение по целым словам')
  await boss('PATCH', '/api/admin/settings', { chatWords: '' })
  sb.say({ type: 'chat', text: 'дерьмо' })
  await until(() => sv.words().length > 2, 3000, 'сообщение')
  need(sv.words()[2] === 'дерьмо', 'пустой список отбор выключает')

  need((await bo('PUT', `/api/friends/${vera.id}`)).json.relation === 'outgoing' && (await ve('PUT', `/api/friends/${boris.id}`)).json.relation === 'friend', 'Борис и Вера друзья')
  const bad = await ve('POST', '/api/reports', { userId: boris.id, reason: 'rude' })
  need(bad.status === 400 && (await ve('POST', '/api/reports', { userId: vera.id, reason: 'spam' })).status === 400, 'причина — из списка, на себя пожаловаться нельзя')
  need((await ve('POST', '/api/reports', { userId: boris.id, roomId: room, text: 'дерьмо', reason: 'abuse', note: 'Мешает смотреть' })).status === 204, 'жалоба принята')
  const bell = (await boss('GET', '/api/notifications')).json.items[0]
  need(bell.kind === 'report' && bell.href === '/admin/reports' && bell.text.includes('Вера') && bell.text.includes('Борис'), 'администратору пришло уведомление')
  const [case1] = (await boss('GET', '/api/admin/reports')).json
  need(case1.about.id === boris.id && case1.by.id === vera.id && case1.text === 'дерьмо' && case1.reason === 'abuse', 'и жалоба видна в управлении')
  need((await boss('GET', '/api/admin/overview')).json.attention.some(x => x.kind === 'reports') && (await ve('GET', '/api/admin/reports')).status === 403, 'обзор о ней напоминает, а зрителям она закрыта')
  need((await boss('POST', `/api/admin/reports/${case1.id}/resolve`)).status === 204 && (await boss('GET', '/api/admin/reports')).json.length === 0 && (await boss('GET', '/api/admin/reports?all=true')).json[0].resolvedBy === 'Мира', '«Разобрано» убирает её из списка')

  need((await ve('PUT', `/api/blocks/${boris.id}`)).status === 204 && (await ve('GET', '/api/blocks')).json[0].name === 'Борис', 'Вера заблокировала Бориса')
  need((await ve('PUT', `/api/blocks/${vera.id}`)).status === 400, 'себя заблокировать нельзя')
  await sleep(300)
  const before = sv.got.length
  sb.say({ type: 'chat', text: 'Вера, ау' })
  sb.say({ type: 'react', emoji: '🔥' })
  sa.say({ type: 'chat', text: 'Борис, тише' })
  await until(() => sv.words().includes('Борис, тише') && sa.words().includes('Вера, ау'), 3000, 'сообщения после блокировки')
  await sleep(200)
  need(!sv.words().includes('Вера, ау') && !sv.got.slice(before).some(m => m.type === 'react') && sa.got.some(m => m.type === 'react'), 'слова и реакции Бориса до неё не доходят, а до Ани — да')
  const again = await sit(vera.token, room)
  need(!again.words().includes('Вера, ау') && again.words().includes('Борис, тише'), 'и при новом входе их нет')
  need(!(await ve('GET', '/api/friends')).json.friends.length && !(await bo('GET', '/api/friends')).json.friends.length, 'дружба кончилась')
  need((await bo('PUT', `/api/friends/${vera.id}`)).status === 404 && (await bo('GET', '/api/friends/search?q=Вера')).json.length === 0 && (await bo('POST', `/api/rooms/${room}/invite`, { userId: vera.id })).status === 404, 'дружить, найти её и позвать он не может')
  need((await bo('POST', `/api/friends/${vera.id}/advice`, { titleId: title })).status === 404, 'и советовать тоже')
  await ve('DELETE', `/api/blocks/${boris.id}`)
  await until(() => sv.words().includes('Вера, ау'), 3000, 'сообщение после разблокировки')
  need((await ve('GET', '/api/blocks')).json.length === 0, 'разблокировала — разговор вернулся')
  await an('PUT', `/api/blocks/${boris.id}`)
  await until(() => !sb.open, 5000, 'выход из комнаты')
  need((await bo('GET', `/api/rooms/${room}`)).status === 404 && (await bo('GET', '/api/rooms')).json.length === 0, 'хозяйка заблокировала — комната для него закрылась')

  // ─── Удаление аккаунта ───
  await ve('PUT', `/api/titles/${title}/list`)
  await ve('PUT', `/api/titles/${title}/score`, { score: 8 })
  await ve('POST', '/api/playlists', { title: 'Верины вечера' })
  await ve('PUT', `/api/friends/${boris.id}`)
  sv.say({ type: 'chat', text: 'Верины слова' })
  await until(() => sa.words().includes('Верины слова'), 3000, 'сообщение')
  const hers = (await ve('POST', '/api/rooms', { titleId: title })).json.id
  await boss('PATCH', `/api/admin/users/${vera.id}`, { note: 'проверка' })
  const holds = `SELECT string_agg(format('SELECT count(*) FROM %I WHERE %I = %L', r.relname, a.attname, :'id'), ' UNION ALL ') FROM pg_constraint c JOIN pg_class r ON r.oid = c.conrelid JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = c.conkey[1] WHERE c.contype = 'f' AND c.confrelid = 'users'::regclass`
  const traces = id => sql(`SELECT sum(count) FROM (${sql(holds, { id })}) x;`)
  need(Number(traces(vera.id)) > 5, 'у Веры есть список, оценка, плейлист, жалоба, запрос и вход')
  need((await ve('GET', '/api/me')).json.canDelete === true && (await ve('DELETE', '/api/me')).status === 204, 'Вера удалила аккаунт')
  need((await ve('GET', '/api/me')).status === 401 && traces(vera.id) === '0' && sql(`SELECT count(*) FROM users WHERE id = :'id'`, { id: vera.id }) === '0', 'вход закрыт, строк о ней не осталось')
  need(sql(`SELECT count(*) FROM notifications WHERE data::text LIKE '%Вера%'`) === '0' && sql(`SELECT count(*) FROM audit WHERE target = 'Вера' OR target_id = :'id'`, { id: vera.id }) === '0', 'имени нет ни в чужих уведомлениях, ни в журнале')
  need((await an('GET', `/api/rooms/${hers}`)).status === 404, 'её комната закрылась')
  await until(() => !sv.open, 5000, 'связь удалённого')
  const late = await sit(anya.token, room)
  need(!late.words().includes('Верины слова') && late.words().includes('Борис, тише'), 'и слов её в чужой комнате больше нет')
  need((await a('DELETE', '/api/me')).status === 204 && (await a('GET', '/api/me')).status === 401, 'гость тоже может')
  const back = await (async () => { await bearer(local.json.token)('DELETE', '/api/me'); return post('/api/auth/local', LOCAL, at('203.0.113.7')) })()
  need(back.status === 200, 'местный зритель после удаления входит заново, уже пустым')
  lm.id = (await bearer(back.json.token)('GET', '/api/me')).json.id

  need((await api('GET', '/api/me')).json.canDelete === true, 'администраторов двое — удалить себя можно')
  need((await boss('DELETE', '/api/me')).status === 204, 'второй администратор ушёл')
  need((await api('GET', '/api/me')).json.canDelete === false, 'остался последний')
  const last = await api('DELETE', '/api/me').then(() => '', e => e.message)
  need(last.includes('409') && last.includes('last_admin'), 'последнему — 409 last_admin')

  await until(() => sql(`SELECT count(*) FROM users WHERE id = :'id'`, { id: mc.id }) === '0', 40000, 'уборка гостей')
  need((await c('GET', '/api/me')).status === 401, 'просроченного гостя убрали вместе с его входом')
  for (const s of [...seats, again, late]) s.close()

  // ─── Загрузки включили снова ───
  await stop()
  stop = await serve({})
  need(await shown(), 'включили загрузки — тайтл из раздачи вернулся')
  await stop()
  console.log('Готово.')
} catch (e) {
  console.log('✗', e.message)
  process.exitCode = 1
} finally {
  for (const s of running) s.kill()
  for (const u of undo) await u().catch(e => console.log('уборка:', e.message))
}
