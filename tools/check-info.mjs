#!/usr/bin/env node
// Договор плагинов версии 2 на живом сервере, без интернета: плагин-марионетка описывает тайтлы, добавляет пункты в меню,
// страницу, дела по расписанию и отметки, а ещё значки, живой поиск и обновления, которые ставятся сами.
// Нужны медиатека фильмов, ffmpeg, psql, cargo и настройка сервера DALYCINEMA_PLUGINS_HOME=true. Если задана
// DALYCINEMA_PLUGINS_DIR, проверяется и встроенный каталог. Всё созданное убирается.
//   node tools/check-info.mjs [http://localhost:8500]
import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { mkdirSync, rmSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'

import { crc32, deflateSync } from 'node:zlib'
import { env, need, people, sleep, sql, until } from './lab.mjs'
import { frame, puppet, stage } from './puppet.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = randomBytes(3).toString('hex')
const undo = []
const person = people(base, undo)
const [admin, viewer] = [person(`Админ ${tag}`, 'viewer,downloader,admin'), person(`Зритель ${tag}`, 'viewer')]
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = admin) => ok(await as('GET', path), path)
const enc = encodeURIComponent
const KEY = `info-${tag}`
const NAME = `Маяк ${tag}`
const provider = `plugin:${KEY}`

/** Одноцветная картинка: столько-то на столько-то точек. */
function png(w, h) {
  const part = (type, data) => { const b = Buffer.concat([Buffer.from(type), data]); const n = Buffer.alloc(4); n.writeUInt32BE(data.length); const c = Buffer.alloc(4); c.writeUInt32BE(crc32(b)); return Buffer.concat([n, b, c]) }
  const head = Buffer.alloc(13)
  head.writeUInt32BE(w, 0)
  head.writeUInt32BE(h, 4)
  head.set([8, 2, 0, 0, 0], 8)
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), part('IHDR', head), part('IDAT', deflateSync(Buffer.alloc((w * 3 + 1) * h, 90))), part('IEND', Buffer.alloc(0))])
}
const data = (kind, raw) => `data:image/${kind};base64,${Buffer.from(raw).toString('base64')}`
const EVIL = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" onload="alert(1)"><script>alert(1)</script><image href="https://a.example/x.png"/><path d="M1 1h9v9z" fill="#fff"/></svg>'

// ─── Марионетка ───
const seen = { calls: [], ticks: [], pictures: 0, gone: 0, runs: [] }
let slow = 0
let login = false
async function act({ call, arg }, host) {
  seen.calls.push(call)
  if (slow) await sleep(slow)
  if (login && call === 'find') throw Object.assign(new Error('сайт просит войти'), { code: 'login' })
  const film = { id: 'б/1', title: NAME, originalTitle: `Beacon ${tag}`, year: 2021, kind: 'movie', poster: `${here}/poster.png`, ids: { imdb: `tt9${tag.replace(/\D/g, '1')}` } }
  if (call === 'find') {
    if (arg.title === 'film') return []
    if (arg.kind !== 'movie') return []
    return [{ ...film, id: 'б/2', title: `${NAME}: совсем другое кино`, year: 1950, ids: {} }, film]
  }
  if (call === 'details') return {
    title: film.title, originalTitle: film.originalTitle, year: 2021, releaseDate: '2021-03-04', overview: 'Смотритель гасит свет.', tagline: 'Свет был', rating: 7.5, votes: 40,
    genres: ['Драма'], countries: ['JP'], studios: [`Студия ${tag}`], runtimeMin: 1, poster: film.poster, backdrop: 'http://127.0.0.1:1/чужое.png',
    people: [{ id: 'п1', name: `Анна ${tag}`, job: 'actor', role: 'Смотритель', photo: `${here}/poster.png` }], ids: film.ids,
  }
  if (call === 'ratings') return [{ source: 'Клуб', name: 'Киноклуб', value: 4, max: 5, votes: 12, url: 'https://club.example/1' }, { source: 'зло', name: 'Зло', value: 9, max: 5 }]
  if (call === 'images') return arg.kind === 'poster' ? [{ url: `${here}/other.png`, kind: 'poster', lang: 'ja' }, { url: film.poster, kind: 'poster', lang: null, width: 300, height: 450 }, { url: 'http://127.0.0.1:1/чужое.png', kind: 'poster' }] : []
  if (call === 'person') return { name: `Анна ${tag}`, bio: 'Играет смотрителей.' }
  if (call === 'recommend') return [{ id: 'x', title: `Причал ${tag}`, year: 2020, kind: 'movie' }]
  if (call === 'actions') return [{ key: 'open', label: `Открыть ${arg.title}`, icon: 'link' }, { key: 'evil', label: 'Зло', icon: '<b>', confirm: 'Точно?' }, { key: 'нельзя', label: 'x' }]
  if (call === 'run') { seen.runs.push(arg); return arg.key === 'evil' ? { link: 'javascript:alert(1)' } : { message: `Готово: ${arg.title.title}`, link: 'https://films.example/1', refresh: true } }
  if (call === 'tick') { seen.ticks.push(arg); if (arg === 'bad') throw new Error('не вышло'); return null }
  if (call === 'markers') return [{ kind: 'opening', startMs: 1000, endMs: 4000 }, { kind: 'ending', startMs: 5000, endMs: 999999 }]
  if (call === 'checkSettings') {
    if ((await host({ op: 'setting', key: 'where' })).ok === 'bad') throw Object.assign(new Error('там ничего нет'), { field: 'where' })
    return null
  }
  if (call === 'page') {
    if (arg.form && !arg.form.name) throw Object.assign(new Error('нужно имя'), { field: 'name' })
    const titles = (await host({ op: 'titles', q: NAME })).ok
    return {
      title: 'Дневник', message: arg.form ? `Здравствуйте, ${arg.form.name}` : null, blocks: [
        { kind: 'heading', text: `Раздел ${arg.path || 'главный'}` }, { kind: 'stats', items: [{ label: 'Нашлось', value: String(titles.length) }] },
        { kind: 'cards', title: 'Полка', items: [{ anilist: NUMBER, kind: 'movie' }] }, { kind: 'form', path: 'hello', submit: 'Поздороваться', fields: [{ key: 'name', label: 'Имя', kind: 'text' }] },
      ],
    }
  }
  throw Object.assign(new Error('не умею'), { code: 'unsupported' })
}
const NUMBER = 900_000_000 + Math.floor(Math.random() * 1e8)
const files = new Map()
const puppets = stage(act, () => { seen.gone++ })
async function serve(handler) {
  const s = http.createServer(async (q, r) => {
    const chunks = []
    for await (const c of q) chunks.push(c)
    await handler(q, r, Buffer.concat(chunks))
  }).listen(0, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  undo.push(async () => { s.close(); s.closeAllConnections() })
  return s.address().port
}
const site = await serve((q, r, body) => {
  const path = q.url.split('?')[0]
  if (path === '/puppet') return puppets(q, r, body)
  if (path === '/poster.png') { seen.pictures++; return r.end(png(300, 450)) }
  return files.has(path) ? r.end(files.get(path)) : r.writeHead(404).end()
})
/** Второй сайт: версия плагина, которая на нём работает, всегда ломается. */
const ruin = await serve((_, r) => r.end(Buffer.concat([Buffer.from('r00000000'), frame({ error: 'сломан' })])))
const here = `http://127.0.0.1:${site}`

const about = (version, more = {}) => ({
  key: KEY, name: `Кинотека ${tag}`, version, description: 'Проверка', author: 'DalyCinema', provides: ['metadata', 'actions', 'schedule', 'pages', 'markers'],
  hosts: [`127.0.0.1:${site}`, `127.0.0.1:${ruin}`], access: ['titles'], icon: data('svg+xml', EVIL), screenshots: [data('png', png(640, 360))],
  links: { source: 'https://films.example/code' }, homepage: 'https://films.example/', categories: ['Проверка'], license: 'CC0', link: 'https://films.example/t/{id}', changelog: '- всё',
  roles: ['admin'], schedule: [{ key: 'sync', name: 'Сверка', every: 5 }, { key: 'bad', name: 'Неудача', every: 60 }], page: { title: 'Дневник', audience: 'admin' },
  settings: [
    { key: 'where', label: 'Где', kind: 'choice', options: [{ value: 'good', label: 'тут' }, { value: 'bad', label: 'там' }], default: 'good' },
    { key: 'names', label: 'Имена', kind: 'list', group: 'Ещё' }, { key: 'code', label: 'Код', kind: 'text', required: true, when: { key: 'where', is: 'bad' } },
  ], ...more,
})
const build = (version, more, port = site) => puppet(about(version, more), port, 2)
async function inspect(wasm) {
  const r = await fetch(`${base}/api/admin/plugins/inspect`, { method: 'POST', headers: { 'authorization': `Bearer ${admin.token}`, 'content-type': 'application/wasm' }, body: wasm })
  return { status: r.status, json: await r.json() }
}
/** События живого потока. */
async function live(path, as = admin, quit = new AbortController()) {
  const r = await fetch(base + path, { headers: { authorization: `Bearer ${as.token}` }, signal: quit.signal })
  if (!r.headers.get('content-type')?.startsWith('text/event-stream')) throw new Error(`${path}: не поток: ${r.status}`)
  const events = []
  let text = ''
  for await (const chunk of r.body.pipeThrough(new TextDecoderStream())) {
    text += chunk
    for (let end; (end = text.indexOf('\n\n')) >= 0; text = text.slice(end + 2)) {
      const line = k => text.slice(0, end).split('\n').find(l => l.startsWith(`${k}:`))?.slice(k.length + 1).trim()
      if (line('data')) events.push({ kind: line('event'), ...JSON.parse(line('data')) })
    }
  }
  return events
}

let failed = false
try {
  // ─── Вид ───
  for (const [icon, why] of [[data('png', png(64, 32)), 'квадрат'], [data('svg+xml', '<svg viewBox="0 0 9 3"/>'), 'квадратный'], [data('png', 'GIF89a'), 'значок'], ['https://a.example/x.png', 'не читается']]) {
    const r = await inspect(build('1.0.0', { icon }))
    need(r.status === 400 && r.json.error.message.includes(why), `негодный значок не принят: ${why}`)
  }
  need((await inspect(build('1.0.0', { links: { site: 'http://films.example/' } }))).status === 400, 'ссылки плагина — только https')
  const offer = (await inspect(build('1.0.0'))).json
  need(/^\/api\/plugins\/art\/[0-9a-f]{64}$/.test(offer.icon) && offer.screenshots.length === 1 && offer.links.site === 'https://films.example/' && offer.links.source && offer.links.support === null && offer.sizeBytes > 1000 && offer.license === 'CC0', 'карточка до установки: значок, снимок, ссылки, условия, размер')
  const icon = await fetch(base + offer.icon)
  const drawn = await icon.text()
  need(icon.headers.get('content-type') === 'image/svg+xml' && icon.headers.get('x-content-type-options') === 'nosniff' && icon.headers.get('content-security-policy').includes('default-src \'none\'') && drawn.includes('M1 1h9v9z') && !/script|onload|example/.test(drawn), 'значок очищен и ничего не выполнит, даже открытый отдельно')
  need((await fetch(base + offer.screenshots[0])).headers.get('content-type') === 'image/png' && (await fetch(`${base}/api/plugins/art/${'0'.repeat(64)}`)).status === 404, 'снимок отдаёт свой сервер')

  let p = ok(await admin('POST', '/api/admin/plugins', { token: offer.token }), 'установка')
  undo.unshift(() => admin('DELETE', `/api/admin/plugins/${p.id}`))
  const change = async body => await admin('PATCH', `/api/admin/plugins/${p.id}`, body)
  ok(await change({ home: true }), 'домашняя сеть')
  const wrong = await change({ values: { where: 'нигде' } })
  need(wrong.status === 400 && wrong.json.error.field === 'where', 'неверная настройка: видно, у какого поля')
  const refused = await change({ values: { where: 'bad', code: 'x' } })
  need(refused.status === 400 && refused.json.error.field === 'where' && refused.json.error.message.includes('там ничего нет'), 'плагин сам отверг настройку, и тоже у поля')
  p = ok(await change({ enabled: true, values: { names: ['один', ' два ', ''] } }), 'включить')
  need(p.enabled && p.values.names.join() === 'один,два' && p.hasPage, 'скрытая обязательная настройка не мешает, список сохранён')

  // ─── Поставщики ───
  const order = (await get('/api/admin/settings')).metadataProviders
  undo.unshift(() => admin('PATCH', '/api/admin/settings', { metadataProviders: order }))
  const listed = await get('/api/admin/providers')
  const mine = listed.find(x => x.id === provider)
  need(['tmdb', 'anilist', 'tvmaze'].every(id => listed.some(x => x.id === id)) && mine.ready && mine.icon === offer.icon && mine.pluginId === p.id && mine.kinds.join() === 'info,images', 'плагин — среди поставщиков информации')
  ok(await admin('PATCH', '/api/admin/settings', { metadataProviders: [provider, 'tmdb', provider, 'мусор'] }), 'порядок')
  need((await get('/api/admin/settings')).metadataProviders.join() === `${provider},tmdb` && (await get('/api/admin/providers'))[0].id === provider, 'порядок поставщиков сохранён, лишнее отброшено')
  need((await viewer('GET', '/api/admin/providers')).status === 403, 'зрителю список поставщиков закрыт')

  // ─── Описание с нуля: файл в медиатеке, о котором знает один плагин ───
  const library = (await get('/api/admin/libraries')).find(l => l.kind === 'movies' && l.enabled !== false)
  const dir = join(library.path, `${NAME} (2021)`)
  mkdirSync(dir, { recursive: true })
  undo.push(async () => { rmSync(dir, { recursive: true, force: true }); sql(`DELETE FROM files WHERE starts_with(path, :'dir');`, { dir }) })
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=24:d=12', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', join(dir, `${NAME} (2021).mkv`)])
  ok(await admin('POST', `/api/admin/libraries/${library.id}/scan`), 'обход')
  const id = await until(() => sql(`SELECT id FROM titles WHERE title = :'name';`, { name: NAME }), 30_000, 'тайтл')
  undo.unshift(() => admin('DELETE', `/api/admin/titles/${id}`))
  let t = await until(async () => { const d = await get(`/api/titles/${id}`); return d.overview && d }, 30_000, 'описание')
  need(t.overview === 'Смотритель гасит свет.' && t.originalTitle === `Beacon ${tag}` && t.year === 2021 && t.genres.includes('Драма') && t.tagline === 'Свет был', 'фильм описан плагином, без ключа TMDB и из-за похожего названия не спутан')
  need(t.sources.overview === provider && t.sources['images.poster'] === provider && (await get(`/api/titles/${id}`, viewer)).sources === null, 'видно, кто заполнил поле, — но только администратору')
  need(t.links[0].url === 'https://films.example/t/%D0%B1%2F1' && t.links[0].icon === offer.icon, 'ссылка на тайтл у поставщика')
  const [own, club] = [t.ratings.find(r => r.source === KEY), t.ratings.find(r => r.source === 'клуб')]
  need(own.value === 7.5 && own.max === 10 && club.value === 4 && club.max === 5 && club.votes === 12 && club.icon === offer.icon && t.ratings.length === 2, 'оценки с разных мест, невозможная отброшена')
  need(t.poster && !t.sources['images.backdrop'] && (await fetch(base + t.poster)).status === 200 && seen.pictures > 0, 'обложку скачал сервер, а с чужого адреса не взял')
  const anna = t.cast.find(c => c.name === `Анна ${tag}`)
  const read = async () => (await get(`/api/people/${anna.id}`)).bio
  need((await until(read, 5000, 'рассказ о человеке')) === 'Играет смотрителей.' && (await read()) && seen.calls.filter(c => c === 'person').length === 1, 'о человеке спросили один раз')
  const marks = () => sql(`SELECT string_agg(m.type || m.start_ms || m.source, ',') FROM markers m JOIN files f ON f.id = m.file_id WHERE f.title_id = :'id';`, { id })
  if ((await get('/api/admin/settings')).markersEnabled) need((await until(marks, 60_000, 'отметки')) === 'opening1000plugin', 'отметка плагина принята, а выходящая за конец файла — нет')

  // Правка человека важнее, остальное обновляется
  sql(`UPDATE titles SET overview = 'Моё', locked = '{overview}', tagline = NULL WHERE id = :'id';`, { id })
  ok(await admin('POST', `/api/admin/titles/${id}/refresh`), 'обновить')
  t = await until(async () => { const d = await get(`/api/titles/${id}`); return d.tagline && d }, 30_000, 'обновление')
  need(t.overview === 'Моё' && t.sources.overview === 'manual', 'правку человека обновление не тронуло')

  // ─── Живой поиск фильмов ───
  const events = await live(`/api/discover/live?q=${enc(NAME)}`)
  const start = events[0]
  need(start.kind === 'start' && start.sources.some(s => s.id === provider && s.icon === offer.icon) && start.sources[0].id === 'library' && start.sources[0].icon === null, 'живой поиск называет, кого спросил, со значками')
  const items = events.filter(e => e.kind === 'items').flatMap(e => e.items.map(i => ({ from: e.source, ...i })))
  need(items.find(i => i.titleId === id && i.available)?.from === 'library' && !items.some(i => i.provider === provider && i.title === NAME), 'своё — от своего сервера, и второй раз от плагина не приходит')
  need(events.at(-1).kind === 'end' && events.at(-1).total === items.length && start.sources.every(s => events.some(e => e.kind === 'source' && e.id === s.id)), 'каждый источник отчитался, итог сошёлся')
  slow = 5000
  const [gone, asked] = [seen.gone, seen.calls.length]
  const quit = new AbortController()
  const quiet = live(`/api/discover/live?q=${enc(`${NAME} тихо`)}`, admin, quit).catch(() => null)
  await until(() => seen.calls.length > asked, 5000, 'вызов плагина')
  quit.abort()
  need(await quiet === null && await until(() => seen.gone > gone, 3000, 'обрыв'), 'ушёл слушатель — вызов плагина прерван')
  slow = 0

  // Тайтл, которого на сервере нет: добавить по находке плагина
  sql(`UPDATE titles SET external_ids = '{}' WHERE id = :'id';`, { id })
  const far = (await get(`/api/admin/metadata/search?q=${enc(NAME)}&kind=movie`)).find?.(h => h.provider === provider && h.title === NAME) ?? (await get(`/api/admin/metadata/search?q=${enc(NAME)}&kind=movie`)).items?.find(h => h.provider === provider)
  need(Number.isSafeInteger(far.id), 'находка плагина — в общем поиске, её номер — обычное число')
  ok(await admin('POST', `/api/admin/titles/${id}/identify`, { ...far }), 'опознать')
  await until(async () => (await get(`/api/titles/${id}`)).links.length === 1, 30_000, 'опознание')
  need(true, 'выбранная вручную находка плагина принята')

  // ─── Порядок у медиатеки ───
  const shelf = async () => (await get('/api/admin/libraries')).find(l => l.id === library.id).options
  const choose = async options => ok(await admin('PATCH', `/api/admin/libraries/${library.id}`, { options }), 'медиатека').options
  undo.unshift(() => admin('PATCH', `/api/admin/libraries/${library.id}`, { options: { providers: null, imageProviders: null } }))
  const plain = await shelf()
  need(plain.providers.join() === [provider, 'tmdb', 'anilist', 'tvmaze'].join() && plain.imageProviders[0] === provider, 'медиатека без своего порядка берёт порядок сервера, и новый плагин в нём уже есть')
  await choose(plain)
  ok(await admin('PATCH', '/api/admin/settings', { metadataProviders: ['tmdb', provider] }), 'порядок')
  need((await shelf()).providers[1] === provider, 'сохранить настройки как есть — не значит закрепить порядок')
  const variants = await get(`/api/admin/titles/${id}/images?kind=poster`)
  need(variants.length === 2 && variants[0].url === `${here}/poster.png` && variants[0].width === 300 && variants.every(v => v.source === provider), 'картинки плагина — на выбор, чужой адрес отброшен')
  const renew = async () => {
    sql(`UPDATE titles SET metadata_at = NULL, tagline = NULL, poster_id = NULL WHERE id = :'id';`, { id })
    const n = seen.calls.filter(c => c === 'details').length
    ok(await admin('POST', `/api/admin/titles/${id}/refresh`), 'обновить')
    await until(() => sql(`SELECT 1 FROM titles WHERE id = :'id' AND metadata_at IS NOT NULL;`, { id }), 30_000, 'обновление')
    const d = await get(`/api/titles/${id}`)
    return { asked: seen.calls.filter(c => c === 'details').length > n, tagline: d.tagline, poster: d.poster }
  }
  await choose({ providers: ['tmdb'], imageProviders: ['tmdb'] })
  const without = await renew()
  need(!without.asked && !without.tagline, 'медиатека, где плагин не выбран, его не спрашивает')
  await choose({ imageProviders: [provider] })
  const pictures = await renew()
  need(pictures.asked && pictures.poster && !pictures.tagline, 'выбран только для картинок — описания не даёт')
  await choose({ providers: null, imageProviders: null })
  const back = await renew()
  need(back.asked && back.tagline === 'Свет был' && back.poster && (await shelf()).providers.includes(provider), 'порядок сброшен — снова как у сервера')

  // ─── Похожее ───
  const pier = sql(`INSERT INTO titles (kind, title, search_names, year) VALUES ('movie', :'name', ARRAY[lower(:'name')], 2020) RETURNING id;`, { name: `Причал ${tag}` })
  undo.unshift(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id: pier }) })
  sql(`UPDATE titles SET anilist_id = ${NUMBER} WHERE id = :'id';`, { id })
  await get(`/api/titles/${id}/similar`)
  need(seen.calls.includes('recommend'), 'плагин спросили о похожем')

  // ─── Меню ───
  const menu = await get(`/api/plugins/actions?title=${id}`)
  need(menu.length === 2 && menu[0].label === `Открыть ${NAME}` && menu[0].icon === 'link' && menu[0].pluginIcon === offer.icon && menu[1].icon === null && menu[1].confirm === 'Точно?' && menu[0].pluginId === p.id, 'пункты меню: лишние ключи и значки отброшены')
  need((await get(`/api/plugins/actions?title=${id}`, viewer)).length === 0 && (await viewer('POST', `/api/plugins/${p.id}/actions/open`, { titleId: id })).status === 404, 'пункты для администратора зрителю не видны и не доступны')
  const did = ok(await admin('POST', `/api/plugins/${p.id}/actions/open`, { titleId: id }), 'действие')
  need(did.message === `Готово: ${NAME}` && did.link === 'https://films.example/1' && did.refresh && seen.runs[0].title.id === id, 'действие выполнено')
  need(!ok(await admin('POST', `/api/plugins/${p.id}/actions/evil`, { titleId: id }), 'действие').link, 'ссылка со скриптом не прошла')

  // ─── Страница ───
  const page = await get(`/api/plugins/${p.id}/page?path=${enc('архив')}`)
  need(page.title === 'Дневник' && page.blocks[0].text === 'Раздел архив' && page.blocks[1].items[0].value === '1' && page.blocks[2].items[0].id === id && page.blocks[3].fields[0].key === 'name', 'страница из блоков; тайтлы плагин видит, карточки собирает сервер')
  const bad = await admin('POST', `/api/plugins/${p.id}/page`, { path: 'hello', form: {} })
  need(bad.status === 400 && bad.json.error.field === 'name', 'ошибка формы — у поля')
  need(ok(await admin('POST', `/api/plugins/${p.id}/page`, { path: 'hello', form: { name: 'Анна' } }), 'форма').message === 'Здравствуйте, Анна', 'форма отправлена')
  need((await viewer('GET', `/api/plugins/${p.id}/page`)).status === 404 && !(await get('/api/plugins/pages', viewer)).length && (await get('/api/plugins/pages')).some(d => d.pluginId === p.id && d.icon === offer.icon), 'страница администратора зрителю закрыта')

  // ─── Расписание ───
  await until(() => seen.ticks.includes('sync') && seen.ticks.includes('bad'), 45_000, 'дела по расписанию')
  const jobs = async () => (await get('/api/admin/schedule')).filter(r => r.pluginId === p.id)
  const [sync, failing] = await until(async () => { const j = await jobs(); return j.every(x => x.lastAt) && [j.find(x => x.key.endsWith(':sync')), j.find(x => x.key.endsWith(':bad'))] }, 5000, 'итоги')
  need(sync.key === `${provider}:sync` && sync.lastError === null && sync.everyMs === 300_000 && sync.icon === offer.icon && failing.lastError === 'не вышло', 'дела идут сами, итог каждого виден')
  const before = seen.ticks.length
  ok(await admin('POST', `/api/admin/schedule/${enc(sync.key)}/run`), 'запуск')
  await until(() => seen.ticks.length > before, 5000, 'запуск вручную')
  need((await admin('POST', `/api/admin/schedule/${enc(`${provider}:нет`)}/run`)).status === 404, 'дело можно запустить и рукой')

  const tried = ok(await admin('POST', `/api/admin/plugins/${p.id}/test`, { q: NAME }), 'проверка')
  need(tried.ok && tried.items.some(i => i.title === NAME && i.note === '2021'), 'проверка показывает, что поставщик нашёл')

  // ─── Управление ───
  need((await get(`/api/admin/search?q=${enc(`Кинотека ${tag}`)}`)).some(f => f.kind === 'plugin' && f.id === p.id && f.icon === offer.icon), 'в поиске по управлению плагин со своим значком')
  need(JSON.stringify(await get('/api/admin/audit')).includes('Сверка'), 'запуск вручную записан в журнал действий')
  login = true
  const beg = await until(async () => { await get(`/api/admin/metadata/search?q=${enc(`${NAME} ${Math.random()}`)}&kind=movie`); const x = (await get('/api/admin/plugins')).find(x => x.id === p.id); return x.needsLogin && x }, 10_000, 'просьба войти')
  const care = (await get('/api/admin/overview')).attention.find(a => a.kind === 'plugins')
  need(beg.lastError.includes('просит войти') && care.icon === offer.icon && care.link === `/admin/plugins/${p.id}`, 'сайт просит войти, а плагин не умеет: это видно в карточке и в «Обзоре»')
  login = false
  await until(async () => { await get(`/api/admin/metadata/search?q=${enc(`${NAME} ${Math.random()}`)}&kind=movie`); return !(await get('/api/admin/plugins')).find(x => x.id === p.id).needsLogin }, 10_000, 'вошли')
  need(!(await get('/api/admin/overview')).attention.some(a => a.kind === 'plugins' && a.link.includes(p.id)), 'вошли — просьбы больше нет')

  // ─── Обновления ───
  const shop = (versions) => {
    const list = versions.map(([version, wasm]) => { files.set(`/p/${version}.wasm`, wasm); return { version, url: `p/${version}.wasm`, sha256: createHash('sha256').update(wasm).digest('hex'), size: wasm.length, date: '2026-12-22' } })
    files.set('/icon.png', png(96, 96))
    files.set('/catalog.json', JSON.stringify({ name: `Каталог ${tag}`, plugins: [{ key: KEY, name: 'Кинотека', author: 'Анна', icon: 'icon.png', screenshots: ['нет.png'], provides: ['metadata'], versions: list }] }))
    sql(`UPDATE plugin_catalogs SET fetched_at = now() - interval '2 hours' WHERE name = :'name';`, { name: `Каталог ${tag}` })
  }
  const now = async () => (await get('/api/admin/plugins')).find(x => x.id === p.id)
  shop([['1.1.0', build('1.1.0')]])
  const catalog = ok(await admin('POST', '/api/admin/plugins/catalogs', { url: `${here}/catalog.json` }), 'каталог')
  undo.unshift(() => admin('DELETE', `/api/admin/plugins/catalogs/${catalog.id}`))
  const entry = (await get('/api/admin/plugins/available')).find(a => a.key === KEY)
  need(entry.icon.startsWith('/api/plugins/art/') && entry.sizeBytes > 0 && entry.updatedAt === '2026-12-22' && (await fetch(base + entry.icon)).headers.get('content-type') === 'image/png' && (await fetch(base + entry.screenshots[0])).status === 404, 'картинки каталога забирает сервер, негодная ничего не ломает')
  need((await now()).update === '1.1.0', 'о новой версии известно')
  ok(await change({ autoUpdate: true }), 'обновлять самому')
  await until(async () => (await now()).version === '1.1.0', 15_000, 'обновление')
  need((await now()).values.names.length === 2 && (await now()).versions[0].version === '1.0.0', 'обновился сам, настройки и прежняя версия остались')
  shop([['1.2.0', build('1.2.0', {}, ruin)]])
  ok(await change({ autoUpdate: true }), 'обновлять самому')
  await until(async () => (await get(`/api/admin/plugins/${p.id}/log`)).some(l => l.text.includes('1.2.0 не заработала')), 30_000, 'откат')
  need((await now()).version === '1.1.0' && (await now()).enabled, 'версия, которая не заработала, снята сама')
  shop([['1.2.0', build('1.2.0', {}, ruin)]])
  const tries = (await get(`/api/admin/plugins/${p.id}/log`)).length
  ok(await change({ autoUpdate: true }), 'обновлять самому')
  await sleep(2500)
  need((await now()).version === '1.1.0' && (await get(`/api/admin/plugins/${p.id}/log`)).length === tries, 'и второй раз её не ставят')
  shop([['1.3.0', build('1.3.0', { hosts: [`127.0.0.1:${site}`, 'films.example'] })]])
  ok(await change({ autoUpdate: true }), 'обновлять самому')
  await sleep(2500)
  need((await now()).version === '1.1.0' && (await now()).update === '1.3.0', 'новый адрес ждёт согласия человека')
  need(ok(await admin('POST', `/api/admin/plugins/${p.id}/rollback`, { version: '1.0.0' }), 'откат').version === '1.0.0', 'вернуть прежнюю версию можно и рукой')

  // ─── Встроенный каталог ───
  if (env.DALYCINEMA_PLUGINS_DIR) {
    const own = (await get('/api/admin/plugins/available')).filter(a => a.catalog === 'builtin')
    const wiki = own.find(a => a.key === 'wikidata')
    need(own.length >= 4 && own.every(a => a.icon && a.sizeBytes > 0 && a.provides.length), `плагины, приехавшие с сервером: ${own.map(a => a.key).join(', ')}`)
    const given = ok(await admin('POST', '/api/admin/plugins/inspect', { url: wiki.url, sha256: wiki.sha256 }), 'встроенный')
    need(given.key === 'wikidata' && given.icon === wiki.icon && given.license.includes('CC0') && (await admin('POST', '/api/admin/plugins/inspect', { url: 'builtin:нет' })).status === 400, 'встроенный ставится так же, как любой другой')
  } else console.log('  DALYCINEMA_PLUGINS_DIR не задана: встроенный каталог не проверен')
} catch (e) {
  failed = true
  console.error('✗', e.message, e.stack.split('\n').find(l => l.includes('check-info'))?.trim())
} finally {
  for (const f of undo) await f().catch(e => console.error('  уборка:', e.message))
}
process.exit(failed ? 1 : 0)
