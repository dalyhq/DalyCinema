// «Кинотеатр» вживую: фильтры, любимое, плейлисты, настройки, правка описаний, медиатеки, бонусы, скачивание, пульт.
// Нужны ffmpeg и свой сервер с пустыми медиатеками «Фильмы» и «Сериалы» (iso.sh). Все названия и люди вымышлены.
// node tools/check-cinema.mjs [http://localhost:8500] [часть…]
import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { client, env, need, people, sleep, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const only = process.argv.slice(3).filter(a => !a.includes('/'))
const media = env.DALYCINEMA_MEDIA_ROOTS.split(',')[0]
const undo = []
const api = await client(base)
const person = people(base, undo)
const json = async (as, path) => { const r = await as('GET', path); if (r.status !== 200) throw new Error(`${path}: ${r.status} ${r.text}`); return r.json }
const same = isDeepStrictEqual
const names = list => list.map(t => t.title).sort()
const put = (path, text) => { const p = join(media, path); mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, text); return p }

// ─── Медиа: короткие ролики из ffmpeg ───

const clips = {}
function clip(path, { size = '320x180', langs = ['rus'], seconds = 30, chapters = false } = {}) {
  const to = join(media, path)
  mkdirSync(dirname(to), { recursive: true })
  const key = [size, langs, seconds, chapters].join()
  if (!clips[key]) {
    const meta = put(`../clip-${Object.keys(clips).length}.txt`, `;FFMETADATA1\n${chapters ? [0, 10, 20].map((s, i) => `[CHAPTER]\nTIMEBASE=1/1\nSTART=${s}\nEND=${s + 10}\ntitle=Глава ${i + 1}\n`).join('') : ''}`)
    clips[key] = `${meta}.mkv`
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `testsrc2=s=${size}:r=12:d=${seconds}`, ...langs.flatMap((_, i) => ['-f', 'lavfi', '-i', `sine=f=${300 + 100 * i}:d=${seconds}`]), '-i', meta,
      '-map', '0:v', ...langs.flatMap((l, i) => ['-map', `${i + 1}:a`, `-metadata:s:a:${i}`, `language=${l}`]), '-map_metadata', String(langs.length + 1), '-map_chapters', String(langs.length + 1),
      '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '24', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '48k', clips[key]])
  }
  copyFileSync(clips[key], to)
  return to
}
const movie = (title, year, more) => `<?xml version="1.0" encoding="UTF-8"?>\n<movie><title>${title}</title><year>${year}</year><plot>Вымышленный фильм «${title}».</plot>${more}</movie>`

clip('movies/Медный остров (2019)/Медный остров (2019).mkv', { size: '1920x1080', langs: ['rus', 'eng'], chapters: true })
put('movies/Медный остров (2019)/movie.nfo', movie('Медный остров', 2019, '<genre>Драма</genre><genre>Приключения</genre><studio>Рога, копыта и Ко</studio><country>Рувания</country><tag>море</tag><mpaa>12+</mpaa><rating>8.2</rating><actor><name>Ида Сомова</name><role>Капитан</role></actor>'))
clip('movies/Ёлка на крыше (2005)/Ёлка на крыше (2005).mkv', { size: '1280x720' })
put('movies/Ёлка на крыше (2005)/movie.nfo', movie('Ёлка на крыше', 2005, '<genre>Комедия</genre><studio>Северный дым</studio><country>Рувания</country><tag>зима</tag><mpaa>0+</mpaa><rating>6.1</rating>'))
clip('movies/The Quiet Harbor (2021)/The Quiet Harbor (2021).mkv', { langs: ['eng'] })
put('movies/The Quiet Harbor (2021)/movie.nfo', movie('The Quiet Harbor', 2021, '<genre>Драма</genre><studio>Северный дым</studio><country>Острова</country><tag>море</tag><mpaa>18+</mpaa><rating>7.4</rating><actor><name>Марк Веретено</name></actor>'))
for (const n of [1, 2, 3]) clip(`series/Тихий маяк (2020)/Season 01/Тихий маяк S01E0${n}.mkv`)
put('series/Тихий маяк (2020)/tvshow.nfo', '<tvshow><title>Тихий маяк</title><year>2020</year><plot>Вымышленный сериал.</plot><genre>Драма</genre><status>Ended</status><mpaa>16+</mpaa></tvshow>')

const libraries = (await api('GET', '/api/admin/libraries')).json
for (const l of libraries) await api('POST', `/api/admin/libraries/${l.id}/scan`)
const catalogue = await until(async () => {
  const { items } = (await api('GET', '/api/titles?limit=100')).json
  const ready = Number(sql('SELECT count(*) FROM titles WHERE metadata_at IS NOT NULL')) >= 4 && Number(sql(`SELECT count(*) FROM jobs WHERE state <> 'failed'`)) === 0
  return items.length >= 4 && ready ? items : null
}, 90000, 'разбор медиатек')
const by = Object.fromEntries(catalogue.map(t => [t.title, t]))
const [island, tree, harbor, beacon] = ['Медный остров', 'Ёлка на крыше', 'The Quiet Harbor', 'Тихий маяк'].map(t => by[t])
need(island && tree && harbor && beacon, 'четыре вымышленных тайтла в каталоге')

const anya = person('Аня', 'viewer')
const kid = person('Кид', 'viewer')
sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: kid.id })
const admin = person('Мира', 'admin')
const vera = person('Вера', 'viewer')
sql(`UPDATE users SET library_ids = ARRAY(SELECT id FROM libraries WHERE kind = 'series') WHERE id = :'id';`, { id: vera.id })

const loader = person('Лев', 'downloader')
const caps = { platform: 'web', video: ['h264'], audio: ['aac', 'opus'], containers: ['mp4'], hdr: false, maxHeight: 2160, maxChannels: 2, ass: true }
const lib = kind => libraries.find(l => l.kind === kind)
const idle = () => until(() => Number(sql(`SELECT count(*) FROM jobs WHERE state <> 'failed' AND attempts = 0 OR state = 'running'`)) === 0, 60000, 'фоновые задачи')

/** Ещё одно устройство того же человека. */
const device = (who, name, platform) => {
  const token = randomBytes(32).toString('base64url')
  const id = sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode(:'hash', 'hex'), :'who', :'name', :'platform', now() + interval '10 minutes') RETURNING id;`, { who: who.id, name, platform, hash: createHash('sha256').update(token).digest('hex') })
  const as = async (method, path, body) => {
    const r = await fetch(base + path, { method, headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json' }, body: body && JSON.stringify(body) })
    const text = await r.text()
    return { status: r.status, text, json: text ? JSON.parse(text) : null }
  }
  return Object.assign(as, { id, token })
}
const quick = async (check, what, ms = 4000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(25)) { const v = await check(); if (v) return v }
  throw new Error(`не дождались: ${what}`)
}
/** Открытое окно кинотеатра: слушает /api/me/live. */
async function listen(as, headers = {}) {
  const ws = new WebSocket(`${base.replace('http', 'ws')}/api/me/live`, { headers: { authorization: `Bearer ${as.token}`, ...headers } })
  const me = { ws, heard: [], closed: false }
  ws.addEventListener('message', e => me.heard.push(JSON.parse(e.data)))
  ws.addEventListener('close', () => { me.closed = true })
  await new Promise((ok, no) => { ws.addEventListener('open', ok); ws.addEventListener('error', () => no(new Error('связь не открылась'))) })
  undo.unshift(async () => ws.close())
  me.next = what => quick(() => me.heard.shift(), what)
  return me
}

const parts = {
  async каталог() {
    const list = async (q, as = anya) => names((await json(as, `/api/titles?${q}`)).items)
    need(same(await list('genres=Комедия,Приключения'), ['Ёлка на крыше', 'Медный остров'].sort()), 'внутри поля — «или»')
    need(same(await list('genres=Драма&countries=Рувания'), ['Медный остров']), 'между полями — «и»')
    need(same(await list(`studios=${encodeURIComponent('Рога%2C копыта и Ко')}`), ['Медный остров']), 'запятая в имени студии')
    need(same(await list('resolution=1080'), ['Медный остров']) && same(await list('resolution=720,1080'), ['Ёлка на крыше', 'Медный остров'].sort()), 'разрешение')
    need(same(await list('audioLang=en'), ['The Quiet Harbor', 'Медный остров'].sort()), 'язык звука')
    need(same(await list('yearFrom=2020'), ['The Quiet Harbor', 'Тихий маяк'].sort()) && same(await list('yearFrom=2000&yearTo=2010'), ['Ёлка на крыше']), 'годы')
    need(same(await list('status=ended'), ['Тихий маяк']) && same(await list('status=continuing'), []), 'закончен или выходит')
    need(same(await list('minRating=7&tags=море'), ['The Quiet Harbor', 'Медный остров'].sort()), 'оценка вместе с тегами')
    need(same((await json(anya, '/api/titles?sort=title')).items.map(t => t.title), ['The Quiet Harbor', 'Ёлка на крыше', 'Медный остров', 'Тихий маяк']), 'сортировка без артикля, «Ё» рядом с «Е»')
    need(same(await list('letter=q'), ['The Quiet Harbor']), 'буква указателя')
    for (const s of ['released', 'played', 'plays', 'runtime', 'size', 'critic']) need((await json(anya, `/api/titles?sort=${s}`)).items.length === 4, `сортировка ${s}`)
    const wrong = await anya('GET', '/api/titles?sort=цвет')
    need(wrong.status === 400 && wrong.json.error.field === 'sort', 'неизвестная сортировка — ошибка поля')

    const f = await json(anya, '/api/titles/facets?genres=Комедия')
    const count = (all, v) => all.find(x => x.value === v)?.count
    need(count(f.genres, 'Драма') === 3 && count(f.genres, 'Комедия') === 1, 'числа жанров — без учёта самого жанра')
    need(f.countries.length === 1 && f.countries[0].count === 1, 'числа остальных полей — с учётом жанра')
    const all = await json(anya, '/api/titles/facets')
    need(same(all.letters, ['Q', 'Ё', 'М', 'Т']) && all.years.min === 2005 && all.years.max === 2021, 'буквы и годы')
    need(all.studios.some(s => s.value === 'Рога%2C копыта и Ко' && s.name === 'Рога, копыта и Ко'), 'запятая в значении записана как %2C')
    need((await json(anya, '/api/titles/facets?genres=Нет')).years === null, 'пусто — годов нет')

    const kids = await json(kid, '/api/titles/facets')
    need(!kids.ageRatings.some(a => ['16+', '18+'].includes(a.value)) && !kids.letters.includes('Q') && (await json(kid, '/api/titles/ids')).length === 2, 'возраст: ни чисел, ни id скрытого')
    const veras = await json(vera, '/api/titles/facets')
    need(same(await json(vera, '/api/titles/ids'), [beacon.id]) && veras.genres.length === 1 && veras.genres[0].count === 1, 'медиатеки: видно только своё')
    need(same((await json(anya, '/api/titles/ids?sort=title')), [harbor, tree, island, beacon].map(t => t.id)), 'id для «выбрать всё» — в том же порядке')

    const eps = await json(anya, `/api/titles/${beacon.id}/episodes`)
    const mark = (id, body) => anya('PUT', `/api/titles/${id}/watched`, body)
    need(same(await list('unplayed=true'), names(catalogue)), 'не начинали ничего')
    await mark(beacon.id, { watched: true, episodeId: eps[0].id })
    await mark(tree.id, { watched: true })
    need(same(await list('inProgress=true'), ['Тихий маяк']) && same(await list('watched=true'), ['Ёлка на крыше']) && !(await list('unplayed=true')).includes('Тихий маяк'), 'начато и просмотрено')
    await mark(beacon.id, { watched: true })
    need((await list('watched=true')).includes('Тихий маяк') && !(await list('inProgress=true')).length, 'весь сериал просмотрен')
    for (const t of [beacon, tree]) await mark(t.id, { watched: false })
  },

  async любимое() {
    const [ep] = await json(anya, `/api/titles/${beacon.id}/episodes`)
    const ida = (await json(anya, `/api/titles/${island.id}`)).cast[0]
    const set = (as, path) => as('PUT', path, { value: true })
    need((await set(anya, `/api/episodes/${ep.id}/favorite`)).status === 204 && (await set(anya, `/api/people/${ida.id}/favorite`)).status === 204, 'серия и человек отмечены')
    await anya('PUT', `/api/titles/${island.id}/rating`, { value: 1 })
    const got = await json(anya, '/api/favorites')
    need(same(names(got.titles), ['Медный остров']) && got.episodes[0]?.episode.id === ep.id && got.episodes[0].titleName === 'Тихий маяк' && got.people[0]?.name === 'Ида Сомова', 'любимое собрано')
    need((await json(anya, `/api/titles/${beacon.id}/episodes`))[0].favorite && (await json(anya, `/api/people/${ida.id}`)).favorite, 'отметки видны у серии и человека')
    need(same(names((await json(anya, '/api/titles?liked=true')).items), ['Медный остров']), 'фильтр «нравится»')
    const mark = (await json(anya, `/api/titles/${harbor.id}`)).cast[0]
    need((await set(kid, `/api/episodes/${ep.id}/favorite`)).status === 404 && (await set(kid, `/api/people/${mark.id}/favorite`)).status === 404, 'скрытое не отметить')
    sql(`UPDATE users SET max_age = 0 WHERE id = :'id';`, { id: anya.id })
    const less = await json(anya, '/api/favorites')
    need(!less.titles.length && !less.episodes.length && !less.people.length, 'скрытое ушло и из любимого')
    sql(`UPDATE users SET max_age = NULL WHERE id = :'id';`, { id: anya.id })
    await anya('PUT', `/api/episodes/${ep.id}/favorite`, { value: false })
    need(!(await json(anya, '/api/favorites')).episodes.length, 'отметка снята')
  },

  async плейлисты() {
    const make = async (as, body) => (await as('POST', '/api/playlists', body)).json
    const one = async (as, id) => json(as, `/api/playlists/${id}`)
    const eps = await json(anya, `/api/titles/${beacon.id}/episodes`)
    const p = await make(anya, { title: 'На вечер', description: 'Спокойное', items: [{ titleId: island.id }, { episodeId: eps[2].id }, { titleId: harbor.id }] })
    need(p.mine && p.canEdit && p.count === 3 && p.items.length === 3 && p.durationMs > 80000 && p.items[1].note.startsWith('S1E3'), 'плейлист создан сразу с пунктами')
    const longer = (await anya('POST', `/api/playlists/${p.id}/items`, [{ season: { titleId: beacon.id, number: 1 } }, { titleId: tree.id }])).json
    need(longer.count === 7, 'сезон добавлен сериями')
    let full = await one(anya, p.id)
    const order = full.items.map(i => i.key).reverse()
    await anya('PUT', `/api/playlists/${p.id}/order`, order)
    need(same((await one(anya, p.id)).items.map(i => i.key), order), 'порядок сохранён')
    await anya('DELETE', `/api/playlists/${p.id}/items/${order[0]}`)
    full = await one(anya, p.id)
    need(full.items.length === 6 && !full.items.some(i => i.key === order[0]), 'пункт убран')

    need((await kid('GET', `/api/playlists/${p.id}`)).status === 404 && !(await json(kid, '/api/playlists')).length, 'закрытый плейлист чужим не виден')
    need((await kid('POST', '/api/playlists', { title: 'Нельзя', items: [{ titleId: harbor.id }] })).status === 404, 'скрытый фильм в плейлист не добавить')
    need((await json(anya, '/api/playlists/people')).some(x => x.id === kid.id), 'есть кого позвать')
    const shared = (await anya('PATCH', `/api/playlists/${p.id}`, { shared: true, editorIds: [vera.id] })).json
    need(shared.shared && same(shared.editors.map(e => e.name), ['Вера']), 'плейлист общий, Вера правит')
    const kids = await one(kid, p.id)
    need(!kids.canEdit && kids.count === kids.items.length && kids.items.every(i => [island.id, tree.id].includes(i.titleId)), 'зритель видит только открытое ему, и счёт — такой же')
    need((await kid('POST', `/api/playlists/${p.id}/items`, [{ titleId: tree.id }])).status === 403, 'зритель не правит')
    const veras = await one(vera, p.id)
    need(veras.canEdit && !veras.mine && veras.items.every(i => i.titleId === beacon.id), 'редактор видит только свои медиатеки')
    need((await vera('POST', `/api/playlists/${p.id}/items`, [{ titleId: island.id }])).status === 404, 'и чужого не добавит')
    await vera('PUT', `/api/playlists/${p.id}/order`, veras.items.map(i => i.key))
    need((await one(anya, p.id)).items.length === 6, 'переставляя видимое, редактор скрытого не теряет')
    need((await vera('PATCH', `/api/playlists/${p.id}`, { shared: false })).status === 403 && (await vera('DELETE', `/api/playlists/${p.id}`)).status === 403, 'закрыть и удалить может владелец')

    const queue = async (as, from) => (await as('POST', '/api/queue', { from })).json
    need(same((await queue(anya, { titleId: beacon.id })).map(i => i.episodeId), eps.map(e => e.id)), 'очередь сериала — его серии по порядку')
    need((await queue(anya, { playlistId: p.id })).length === 6 && (await queue(anya, { playlistId: p.id, shuffle: true })).length === 6, 'очередь из плейлиста')
    need((await kid('POST', '/api/queue', { from: { titleId: harbor.id } })).status === 404, 'очередь из скрытого не собрать')
    const c = (await anya('POST', '/api/collections', { title: 'Море' })).json

    const bulk = (as, body) => as('POST', '/api/titles/bulk', body)
    need((await bulk(anya, { ids: [island.id, harbor.id], action: 'collection', value: c.id })).json.done === 2 && (await queue(anya, { collectionId: c.id })).length === 2, 'несколько тайтлов — в подборку, из неё — очередь')
    const b = (await bulk(kid, { ids: [island.id, harbor.id], action: 'list' })).json
    need(b.done === 1 && b.skipped.length === 1 && b.skipped[0].id === harbor.id, 'скрытое в общих действиях пропущено')
    await bulk(anya, { ids: catalogue.map(t => t.id), action: 'watched' })
    need((await json(anya, '/api/titles?watched=true')).total === 4, 'всё отмечено просмотренным')
    await bulk(anya, { ids: catalogue.map(t => t.id), action: 'unwatched' })
    need((await json(anya, '/api/titles?watched=true')).total === 0, 'и обратно')
    need((await bulk(anya, { ids: [island.id], action: 'сжечь' })).json.error.field === 'action', 'неизвестное действие — ошибка поля')
    need((await anya('DELETE', `/api/playlists/${p.id}`)).status === 204, 'плейлист удалён')
  },

  async настройки() {
    const set = (as, path, body) => as('PATCH', path, body)
    const mine = body => set(anya, '/api/me/settings', body)
    const before = (await json(anya, '/api/me')).settings
    need(before.player.skipBackMs === 10000 && before.home.sections.length === 0 && before.subtitleStyle.color === '#ffffff', 'у старых настроек новое — по умолчанию')
    const s = (await mine({ player: { stillWatching: 3 }, subtitleStyle: { size: 150 }, catalog: { view: 'list' } })).json
    need(s.player.stillWatching === 3 && s.player.skipBackMs === 10000 && s.subtitleStyle.size === 150 && s.quality === before.quality, 'вложенное правится частично')
    for (const [body, name] of [[{ subtitleStyle: { size: 900 } }, 'subtitleStyle.size'], [{ player: { maxBitrate: { away: 5 } } }, 'player.maxBitrate.away'], [{ dates: 'как-нибудь' }, 'dates'], [{ player: { skipBackMs: 'много' } }, 'player.skipBackMs'], [{ quality: '9000' }, 'quality']]) {
      const r = await mine(body)
      need(r.status === 400 && r.json.error.field === name, `ошибка поля ${name}`)
    }

    const films = libraries.find(l => l.kind === 'movies')
    await mine({ home: { rows: [films.id], sections: [{ id: `library:${films.id}`, hidden: false }, { id: 'new', hidden: true }] } })
    let home = await json(anya, '/api/home')
    need(home.shelves[0].id === `library:${films.id}` && home.shelves[0].title === films.name && home.shelves[0].items.length === 3 && !home.shelves.some(x => x.id === 'new'), 'полка медиатеки первой, спрятанной нет')
    need((await json(anya, '/api/home?all=true')).shelves.find(x => x.id === 'new')?.hidden, 'настройкам видны и спрятанные')
    await anya('PUT', `/api/titles/${tree.id}/watched`, { watched: true })
    await mine({ home: { hideWatched: true } })
    home = await json(anya, '/api/home')
    need(home.shelves[0].items.length === 2 && !home.shelves.some(x => x.items.some(t => t.id === tree.id)), 'просмотренное с главной ушло')
    await anya('PUT', `/api/titles/${tree.id}/watched`, { watched: false })
    await set(vera, '/api/me/settings', { home: { rows: [films.id] } })
    need(!(await json(vera, '/api/home')).shelves.some(x => x.id.startsWith('library:')), 'закрытая медиатека полки не даёт')
    await mine({ home: { rows: [], sections: [], hideWatched: false } })

    const server = async body => { try { return (await api('PATCH', '/api/admin/settings', body)).json } catch (e) { return JSON.parse(e.message.slice(e.message.indexOf('{'))) } }
    const s0 = (await api('GET', '/api/admin/settings')).json
    need(s0.playback.crf === 21 && s0.playback.resumeMaxPct === 93 && s0.trickplay.width === 320, 'настройки сервера: прежнее поведение по умолчанию')
    for (const [body, name] of [[{ playback: { crf: 60 } }, 'playback.crf'], [{ playback: { preset: 'veryfast -f null' } }, 'playback.preset'], [{ playback: { toneMappingAlgorithm: 'hable,movie=/etc/passwd' } }, 'playback.toneMappingAlgorithm'], [{ playback: { stereoBoost: 9 } }, 'playback.stereoBoost'], [{ trickplay: { width: 5 } }, 'trickplay.width'], [{ playback: { throttle: 'да' } }, 'playback.throttle']])
      need((await server(body)).error?.field === name, `ошибка поля ${name}`)
    const css = (await server({ branding: { loginText: ' Добро пожаловать ', css: `@import 'http://evil.test/a.css'; .x{background:url(http://evil.test/b);color:red}` } })).branding.css
    need(!/url\(|@import/i.test(css) && css.includes('color:red'), 'стили очищены')
    const pub = await (await fetch(`${base}/api/auth/methods`)).json()
    need(pub.branding.loginText === 'Добро пожаловать' && pub.branding.css === css, 'оформление видно на странице входа')
    await server({ branding: { loginText: null, css: null } })

    const caps = { platform: 'web', video: ['h264', 'hevc'], audio: ['aac'], containers: ['mp4'], hdr: false, maxHeight: null, maxChannels: null, ass: false }
    const play = async (as, body = {}) => { const r = await as('POST', '/api/playback', { titleId: island.id, caps, ...body }); if (r.status !== 200) throw new Error(r.text); return r.json }
    const at = async (id, positionMs, state = 'playing') => anya('POST', `/api/playback/${id}/progress`, { positionMs, state })
    const position = async () => (await json(anya, `/api/titles/${island.id}`)).target
    await server({ playback: { resumeMinPct: 40, resumeMaxPct: 80 } })
    let p = await play(anya)
    await at(p.id, 1000); await at(p.id, 9000)
    need((await position()).state === 'start', 'раньше порога место не запоминается')
    await at(p.id, 15000)
    need((await position()).positionMs === 15000, 'после порога — запоминается')
    await at(p.id, 3000)
    need((await position()).positionMs === 0, 'вернулся к началу — начнёт сначала')
    await at(p.id, 25000)
    need((await position()).state === 'rewatch', 'после верхнего порога — просмотрено')
    await server({ playback: { resumeMinPct: 0, resumeMaxPct: 93 } })
    await anya('PUT', `/api/titles/${island.id}/watched`, { watched: false })

    const codec = async x => (await (await fetch(base + x.url)).text()).match(/CODECS="([^"]+)"/)[1]
    const segment = async x => (await fetch(`${base}/api/playback/${x.id}/hls/v/0.m4s`)).status
    const ok = await server({ playback: { preset: 'superfast', crf: 28, threads: 2, hevcOutput: true, throttle: false, stereoBoost: 1.5 } })
    need(ok.playback?.hevcOutput && ok.playback.crf === 28, 'настройки кодировщика проверены настоящим ffmpeg')
    p = await play(anya, { quality: '720' })
    need(p.decision.video === 'transcode' && (await codec(p)).startsWith('hvc1') && await segment(p) === 200, 'перекодирование в HEVC играет')
    p = await play(anya, { quality: '720', caps: { ...caps, video: ['h264'] } })
    need((await codec(p)).startsWith('avc1') && await segment(p) === 200, 'кто не умеет HEVC, получает H.264')
    await server({ playback: { preset: 'veryfast', crf: 21, threads: 0, hevcOutput: false, throttle: true, stereoBoost: 1 } })
    need((await play(anya)).decision.video === 'copy', 'без предела битрейта — как есть')
    await mine({ player: { maxBitrate: { home: 500000 } } })
    p = await play(anya)
    const master = await (await fetch(base + p.url)).text()
    need(p.decision.video === 'transcode' && /x480,/.test(master), 'предел человека — перекодирование в меньший кадр')
    await mine({ player: { maxBitrate: { home: null } } })
    for (const id of [p.id]) await anya('DELETE', `/api/playback/${id}`)
  },

  async правка() {
    const at = `/api/admin/titles/${tree.id}`
    const call = async (method, path, body) => { const r = await admin(method, path, body); if (r.status >= 300) throw new Error(`${method} ${path}: ${r.status} ${r.text}`); return r.json }
    const form = () => call('GET', `${at}/edit`)
    const refused = async (method, path, body, name) => { const r = await admin(method, path, body); need(r.status === 400 && r.json.error.field === name, `ошибка поля ${name}`) }
    const e0 = await form()
    need(e0.title === 'Ёлка на крыше' && e0.ageRating === '0+' && same(e0.tags, ['зима']) && !e0.locked.length, 'форма правки отдаёт все поля')
    need((await anya('GET', `${at}/edit`)).status === 403, 'зрителю правка закрыта')
    const sent = { title: 'Ёлка на крыше 2', nativeTitle: 'Tannenbaum', sortTitle: '1', tagline: 'Высоко', year: 2006, endYear: null, releaseDate: '2006-12-30', rating: 9.1, status: 'ended', genres: ['Комедия', ' комедия ', 'Сказка'], tags: ['снег'], studios: ['Дом'], countries: ['Рувания'],
      people: [{ name: 'Лада Морошка', job: 'Актёр', role: 'Снегурочка' }, { name: 'Пётр Свирель', job: 'Режиссёр', role: null }], externalIds: { tmdb: '900000001', imdb: 'tt0000009' } }
    const page = await call('PATCH', at, sent)
    need(page.title === sent.title && page.tagline === 'Высоко' && same(page.tags, ['снег']) && page.cast[0].role === 'Снегурочка' && page.crew[0].name === 'Пётр Свирель', 'правка видна на странице')
    const e1 = await form()
    need(same(e1.genres, ['Комедия', 'Сказка']) && e1.rating === 9.1 && e1.releaseDate === '2006-12-30' && same(e1.externalIds, { imdb: 'tt0000009', tmdb: '900000001' }) && same(e1.locked, Object.keys(sent).sort()), 'присланное закреплено')
    need((await json(anya, '/api/titles?sort=title')).items[0].id === tree.id, 'сортировка — по своему названию')
    await refused('PATCH', at, { title: ' ' }, 'title')
    await refused('PATCH', at, { releaseDate: 'завтра' }, 'releaseDate')
    await refused('PATCH', at, { rating: 11 }, 'rating')
    await refused('PATCH', at, { ageRating: 'детям' }, 'ageRating')
    await refused('PATCH', at, { externalIds: { imdb: 'nm1' } }, 'externalIds.imdb')
    await refused('PATCH', `/api/admin/titles/${island.id}`, { externalIds: { tmdb: '900000001' } }, 'externalIds.tmdb')
    // Обновление перечитывает .nfo с прежними полями: закреплённое должно устоять
    const settled = () => until(() => Number(sql(`SELECT count(*) FROM jobs WHERE state IN ('queued', 'running')`)) === 0 || null, 60000, 'задачи')
    await call('PATCH', at, { externalIds: {}, unlock: ['year', 'externalIds'] })
    need((await admin('POST', '/api/admin/titles/bulk', { ids: [tree.id], action: 'refresh' })).json.done === 1, 'обновление поставлено')
    await settled()
    const e2 = await form()
    need(e2.title === sent.title && same(e2.tags, ['снег']) && e2.people.length === 2 && e2.year === 2005 && !e2.locked.includes('year'), 'закреплённое устояло, отпущенное вернулось из источника')

    const png = join(media, '../logo.png')
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=red@0.0:s=600x200,format=rgba', '-frames:v', '1', png])
    const upload = (kind, body, type) => admin('PUT', `${at}/images/${kind}`, body, { 'content-type': type })
    const put1 = await upload('logo', readFileSync(png), 'image/png')
    const e3 = put1.json
    need(put1.status === 200 && e3.images.logo && e3.locked.includes('images.logo'), 'логотип загружен файлом и закреплён')
    need((await json(anya, `/api/titles?genres=${encodeURIComponent('Сказка')}`)).items[0].logo === e3.images.logo, 'логотип есть у карточки')
    const small = await fetch(`${base}${e3.images.logo}?w=320`)
    need(small.headers.get('content-type') === 'image/png' && Buffer.from(await small.arrayBuffer())[25] === 6, 'уменьшенный логотип остался прозрачным')
    const bad = await upload('poster', Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"/>'), 'image/svg+xml')
    need(bad.status === 400 && bad.json.error.field === 'file', 'SVG не принимается')
    for (const url of [`${base}/api/health`, 'https://127.0.0.1/a.png', 'https://localhost/a.png', 'file:///etc/passwd', 'https://192.168.1.1/a.png']) await refused('PUT', `${at}/images/poster`, { url }, 'url')
    await refused('GET', `${at}/images?kind=banner`, undefined, 'kind')
    need(same(await call('GET', `${at}/images?kind=poster`), []), 'без номеров поставщиков предлагать нечего')
    need((await call('DELETE', `${at}/images/logo`)).images.logo === null, 'логотип снят')

    const [ep] = await json(anya, `/api/titles/${beacon.id}/episodes`)
    const e = await call('PATCH', `/api/admin/episodes/${ep.id}`, { title: 'Первый огонь', overview: 'Зажгли.', airDate: '2020-05-01' })
    need(e.title === 'Первый огонь' && e.season === 1, 'серия исправлена')
    await refused('PATCH', `/api/admin/episodes/${ep.id}`, { number: 2 }, 'number')
    need((await call('PATCH', `/api/admin/episodes/${ep.id}`, { season: 4, number: 7 })).season === 4, 'серия переставлена')
    await call('PATCH', `/api/admin/episodes/${ep.id}`, { season: 1, number: 1 })

    const bulk = (action, value, ids = [tree.id, island.id]) => call('POST', '/api/admin/titles/bulk', { ids, action, value })
    need((await bulk('addTags', ['Снег', 'вечер'])).done === 2 && same((await form()).tags, ['снег', 'вечер']), 'теги добавлены без повторов')
    await bulk('watched')
    need((await json(admin, '/api/titles?watched=true')).items.length === 2, 'отмечено просмотренным')
    await bulk('unwatched')

    // Перенос в другую медиатеку
    mkdirSync(join(media, 'archive'), { recursive: true })
    const films = libraries.find(l => l.kind === 'movies')
    const store = await call('POST', '/api/admin/libraries', { name: 'Архив', kind: 'movies', path: join(media, 'archive') })
    undo.unshift(async () => { await admin('POST', '/api/admin/titles/bulk', { ids: [tree.id], action: 'setLibrary', value: films.id }); await admin('DELETE', `/api/admin/libraries/${store.id}`) })
    const moved = await bulk('setLibrary', store.id, [tree.id, beacon.id])
    need(moved.done === 1 && moved.skipped[0].id === beacon.id && moved.skipped[0].reason.includes('вид'), 'фильм перенесён, сериал в фильмы — нет')
    const folder = 'Ёлка на крыше (2005)'
    need(existsSync(join(media, 'archive', folder, 'movie.nfo')) && !existsSync(join(media, 'movies', folder)), 'папка переехала целиком')
    await call('POST', `/api/admin/libraries/${films.id}/scan`)
    await settled()
    need((await json(anya, `/api/titles?library=${store.id}`)).items[0]?.id === tree.id && (await json(anya, `/api/titles/${tree.id}`)).available, 'каталог знает новое место и после обхода')

    // Удаление файла
    const second = clip('movies/Медный остров (2019)/Медный остров (2019) - 720p.mkv', { size: '1280x720' })
    await call('POST', `/api/admin/libraries/${films.id}/scan`)
    const id = await until(() => sql(`SELECT id FROM files WHERE path LIKE '%- 720p.mkv' AND state = 'matched' AND NOT missing`) || null, 30000, 'вторая версия')
    const what = await call('GET', `/api/admin/files/${id}`)
    need(what.path === second && what.title === 'Медный остров' && !what.last && what.sizeBytes > 1000 && existsSync(second), 'сказано, что исчезнет')
    need((await anya('DELETE', `/api/admin/files/${id}`)).status === 403 && existsSync(second), 'зритель файл не удалит')
    need((await call('DELETE', `/api/admin/files/${id}`)).path === second && !existsSync(second) && existsSync(join(media, 'movies/Медный остров (2019)/movie.nfo')), 'удалён один названный файл')
    // Папка-ссылка наружу: удалить через неё нельзя
    mkdirSync(join(media, '../outside'), { recursive: true })
    const secret = put('../outside/чужое.mkv', 'x')
    rmSync(join(media, 'movies/ссылка'), { force: true }); symlinkSync(join(media, '../outside'), join(media, 'movies/ссылка'))
    const trap = sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime) VALUES (:'lib', :'path', 'video', 1, now()) RETURNING id;`, { lib: films.id, path: join(media, 'movies/ссылка/чужое.mkv') }).split('\n')[0]
    need((await admin('DELETE', `/api/admin/files/${trap}`)).status === 400 && existsSync(secret), 'по ссылке за пределы медиатеки не удаляет')
    rmSync(join(media, 'movies/ссылка'), { force: true })
    sql(`DELETE FROM files WHERE id = :'id';`, { id: trap })
  },

  async бонусы() {
    const count = () => Number(sql('SELECT count(*) FROM titles'))
    const was = count()
    const dir = 'movies/Медный остров (2019)'
    clip(`${dir}/Медный остров (2019)-trailer.mkv`); clip(`${dir}/Trailers/Первый взгляд.mkv`); clip(`${dir}/Behind The Scenes/На верфи.mkv`); clip(`${dir}/Sample/sample.mkv`)
    clip('series/Тихий маяк (2020)/Extras/Смотритель-interview.mkv')
    clip('movies/The Quiet Harbor (2021)/The Quiet Harbor (2021)-deleted.mkv')
    for (const l of libraries) await api('POST', `/api/admin/libraries/${l.id}/scan`)
    const got = await until(async () => { const d = await json(anya, `/api/titles/${island.id}`); return d.extras.length === 3 && d.extras.every(x => x.still) && d }, 60000, 'бонусы фильма')
    await idle()
    need(count() === was, 'бонусы не стали отдельными фильмами')
    need(same(got.extras.map(x => x.kind), ['trailer', 'trailer', 'behind']), 'виды бонусов')
    need(got.extras.every(x => x.durationMs > 29000) && same(got.extras.map(x => x.title).sort(), ['На верфи', 'Первый взгляд', 'Трейлер'].sort()), 'длительность и имена')
    need(got.trailers.filter(x => x.source === 'local').length === 2 && got.trailers[0].id === got.extras[0].id && got.versions.length === 1, 'трейлеры — и в своём списке, а версией фильма не стали')
    const show = await json(anya, `/api/titles/${beacon.id}`)
    need(show.extras.length === 1 && show.extras[0].kind === 'interview' && show.extras[0].title === 'Смотритель' && (await json(anya, `/api/titles/${beacon.id}/episodes`)).length === 3, 'интервью — у сериала, а не серией')
    const v = got.versions[0]
    need(v.video.bitDepth === 8 && v.video.pixelFormat === 'yuv420p' && Math.round(v.video.fps) === 12 && v.video.profile && v.canSave === false, 'подробности о картинке')

    const play = (as, body) => as('POST', '/api/playback', { caps, ...body })
    const x = got.extras.find(e => e.kind === 'behind')
    const marks = () => sql(`SELECT (SELECT jsonb_agg(to_jsonb(w)) FROM watch_state w WHERE user_id = :'u' AND title_id = :'t'), (SELECT jsonb_agg(to_jsonb(w)) FROM watch_log w WHERE user_id = :'u' AND title_id = :'t');`, { u: anya.id, t: island.id })
    const before = marks()
    const s = (await play(anya, { titleId: island.id, extraId: x.id })).json
    need(same(s.extra, { id: x.id, kind: 'behind', title: x.title }) && s.positionMs === 0 && !s.next && !s.markers.length && !s.chapters.length && s.version.id === x.id, 'бонус играет в своём плеере')
    need((await fetch(`${base}${s.url}`)).status === 200, 'и отдаётся')
    await anya('POST', `/api/playback/${s.id}/progress`, { positionMs: 20000, state: 'playing' })
    await anya('POST', `/api/playback/${s.id}/progress`, { positionMs: 29500, state: 'ended' })
    need(marks() === before, 'просмотр бонуса не отмечает фильм')
    await anya('DELETE', `/api/playback/${s.id}`)
    const film = (await play(anya, { titleId: island.id })).json
    need(same(film.chapters.map(c => [c.startMs, c.title]), [[0, 'Глава 1'], [10000, 'Глава 2'], [20000, 'Глава 3']]) && film.extra === null, 'главы фильма')
    await anya('DELETE', `/api/playback/${film.id}`)

    await admin('PATCH', `/api/admin/users/${anya.id}`, { limits: { streams: 1 } })
    const other1 = (await play(device(anya, 'Планшет', 'ipados'), { titleId: island.id, extraId: x.id })).json
    need((await play(anya, { titleId: island.id, extraId: got.extras[0].id })).json.error.code === 'streams_limit', 'предел просмотров считает и бонусы')
    await admin('DELETE', `/api/admin/playing/${other1.id}`)
    await admin('PATCH', `/api/admin/users/${anya.id}`, { limits: { streams: null } })
    const secret = (await json(anya, `/api/titles/${harbor.id}`)).extras[0]
    need((await play(kid, { titleId: harbor.id, extraId: secret.id })).status === 404 && (await play(kid, { titleId: tree.id, extraId: secret.id })).status === 404, 'бонус скрытого фильма не открыть и через чужой тайтл')
    need((await fetch(`${base}${secret.still}`, { headers: { authorization: `Bearer ${kid.token}` } })).status === 404, 'и кадр его тоже скрыт')
    // Фильм лежит и в открытой медиатеке, и в закрытой, а бонус — в закрытой
    sql(`UPDATE files SET library_id = :'lib' WHERE title_id = :'t' AND kind = 'video';`, { lib: lib('series').id, t: harbor.id })
    const other = (await json(vera, `/api/titles/${harbor.id}`)).extras
    need(!other.length && (await play(vera, { titleId: harbor.id, extraId: secret.id })).status === 404, 'бонус из закрытой медиатеки не виден')
    sql(`UPDATE files SET library_id = :'lib' WHERE title_id = :'t' AND kind = 'video';`, { lib: lib('movies').id, t: harbor.id })
  },

  async скачивание() {
    const file = join(media, 'movies/Медный остров (2019)/Медный остров (2019).mkv')
    writeFileSync(file.replace('.mkv', '.rus.srt'), Buffer.from([...Buffer.from('1\n00:00:01,000 --> 00:00:02,500\n'), 0xcf, 0xf0, 0xe8, 0xf7, 0xe0, 0xeb, 0x0a]))
    await api('POST', `/api/admin/libraries/${lib('movies').id}/scan`)
    const version = async () => (await json(loader, `/api/titles/${island.id}`)).versions[0]
    await until(async () => (await version()).subtitles.length, 40000, 'субтитры рядом')
    await idle()
    const v = await version()
    const get = (as, path, headers = {}) => fetch(base + path, { headers: { authorization: `Bearer ${as.token}`, ...headers } })
    const at = `/api/versions/${v.id}/download`
    need(v.canSave && (await get(anya, at)).status === 403, 'скачивает только тот, кому можно')
    const whole = await get(loader, at)
    const data = Buffer.from(await whole.arrayBuffer())
    const original = readFileSync(file)
    need(whole.status === 200 && data.equals(original) && !whole.headers.get('content-encoding'), `файл целиком, ${data.length} байт`)
    need(decodeURIComponent(whole.headers.get('content-disposition').split(`UTF-8''`)[1]) === 'Медный остров (2019) [1080p].mkv', 'имя файла человеческое')
    const rest = await get(loader, at, { 'range': 'bytes=1000-', 'if-range': whole.headers.get('last-modified') })
    need(rest.status === 206 && Buffer.from(await rest.arrayBuffer()).equals(original.subarray(1000)) && rest.headers.get('content-range') === `bytes 1000-${original.length - 1}/${original.length}`, 'докачка с места')
    const changed = await get(loader, at, { 'range': 'bytes=1000-', 'if-range': 'Mon, 01 Jan 2001 00:00:00 GMT' })
    need(changed.status === 200 && (await changed.arrayBuffer()).byteLength === original.length, 'файл сменился — сначала, а не склейка двух разных')
    const sub = await get(loader, `/api/subtitles/${v.subtitles[0].id}/download`)
    const text = await sub.text()
    need(sub.status === 200 && text.includes('Причал') && text.includes('00:00:01,000 --> 00:00:02,500') && decodeURIComponent(sub.headers.get('content-disposition')).endsWith('Медный остров (2019).ru.srt'), 'субтитры — в SRT и UTF-8')
    need((await get(anya, `/api/subtitles/${v.subtitles[0].id}/download`)).status === 403, 'и они — с тем же правом')
    const secret = sql(`SELECT id FROM files WHERE title_id = :'t' AND kind = 'video';`, { t: harbor.id })
    sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: loader.id })
    need((await get(loader, `/api/versions/${secret}/download`)).status === 404, 'скрытое по возрасту не скачать')
    sql(`UPDATE users SET max_age = NULL, library_ids = ARRAY[:'lib'::uuid] WHERE id = :'id';`, { id: loader.id, lib: lib('series').id })
    need((await get(loader, at)).status === 404, 'и из закрытой медиатеки тоже')
    sql(`UPDATE users SET library_ids = NULL WHERE id = :'id';`, { id: loader.id })
    // Право и предел качества — у самого человека
    const limits = async (l) => { const r = await admin('PATCH', `/api/admin/users/${anya.id}`, { limits: l }); need(r.status === 200, `пределы ${JSON.stringify(l)}`) }
    const mine = async () => [(await json(anya, `/api/titles/${island.id}`)).versions[0].canSave, (await get(anya, at, { range: 'bytes=0-1' })).status]
    await limits({ download: true })
    need(same(await mine(), [true, 206]), 'право скачивать без роли')
    await limits({ download: true, height: 720 })
    need(same(await mine(), [false, 403]), 'качество выше разрешённого не скачать')
    await limits({ download: false, height: null })
    need(same(await mine(), [false, 403]), 'право снято')
    const ep = sql(`SELECT f.id FROM files f WHERE path LIKE '%S01E02.mkv';`)
    need(decodeURIComponent((await get(loader, `/api/versions/${ep}/download`, { range: 'bytes=0-1' })).headers.get('content-disposition')).includes('Тихий маяк (2020) S01E02'), 'имя серии')
  },

  async пульт() {
    const zoya = person('Зоя', 'viewer')
    const [phone, tv] = [device(zoya, 'Телефон', 'ios'), device(zoya, 'Телевизор', 'tvos')]
    const players = async as => (await json(as, '/api/devices/players')).map(d => [d.name, d.platform, d.current])
    const say = (as, to, c) => as('POST', `/api/devices/${to.id}/command`, c)
    need(!(await players(phone)).length && (await say(phone, tv, { type: 'pause' })).json.error.code === 'device_offline', 'никто не на связи')
    const screen = await listen(tv); const pocket = await listen(phone)
    need(same(await players(phone), [['Телефон', 'ios', true], ['Телевизор', 'tvos', false]]), 'видны свои открытые устройства')
    need(!(await players(anya)).length && !(await players(admin)).length, 'чужие не видны никому, и администратору тоже')

    // Живая команда
    const t0 = performance.now()
    need((await say(phone, tv, { type: 'play', titleId: island.id, positionMs: 5000, volume: 1 })).status === 204, 'команда принята')
    const heard = await screen.next('команда')
    need(same(heard, { type: 'command', command: { type: 'play', titleId: island.id, positionMs: 5000 }, from: 'Телефон' }) && !pocket.heard.length, `дошла только до телевизора за ${Math.round(performance.now() - t0)} мс, без лишнего`)
    const s = (await tv('POST', '/api/playback', { titleId: island.id, caps: { ...caps, platform: 'tvos' } })).json
    await tv('POST', `/api/playback/${s.id}/progress`, { positionMs: 5000, state: 'playing' })
    await sleep(1200)
    const now = async () => (await json(phone, '/api/devices/players')).find(d => d.id === tv.id).playing
    const on = await now()
    need(on.titleId === island.id && on.title === 'Медный остров' && on.positionMs > 6000 && on.positionMs < 8000 && on.durationMs > 29000 && !on.paused, 'видно, что и где играет')
    await tv('POST', `/api/playback/${s.id}/progress`, { positionMs: 7000, state: 'paused' })
    const still = await now()
    need(still.paused && still.positionMs === 7000, 'на паузе место стоит')

    // Две вкладки одного входа
    const second = await listen(tv)
    await say(phone, tv, { type: 'open', titleId: tree.id }); await second.next('открыть'); await sleep(100)
    need(!screen.heard.length, 'фильм открывает одна вкладка')
    screen.ws.send('{"type":"here"}'); await sleep(100)
    await say(phone, tv, { type: 'open', titleId: tree.id }); await screen.next('открыть'); await sleep(100)
    need(!second.heard.length, 'та, которой пользовались последней')
    await say(phone, tv, { type: 'pause' })
    need((await screen.next('пауза')).command.type === 'pause' && (await second.next('пауза')).command.type === 'pause', 'паузу слышат обе')
    second.ws.close()

    for (const [c, field] of [[{ type: 'seek' }, 'positionMs'], [{ type: 'volume', volume: 7 }, 'volume'], [{ type: 'message', text: ' ' }, 'text'], [{ type: 'open' }, 'titleId']]) {
      const r = await say(phone, tv, c)
      need(r.status === 400 && r.json.error.field === field, `ошибка поля ${field}`)
    }
    need((await say(phone, tv, { type: 'format' })).status === 400, 'незнакомая команда не проходит')

    // Чужое
    need((await say(anya, tv, { type: 'pause' })).status === 404, 'чужого устройства для человека нет')
    need((await say(admin, tv, { type: 'pause' })).status === 403 && (await say(admin, tv, { type: 'play', titleId: island.id })).status === 403 && !screen.heard.length, 'администратор чужим экраном не управляет')
    need((await say(admin, tv, { type: 'message', text: 'Скоро перезапуск' })).status === 204, 'но написать может')
    need(same(await screen.next('сообщение'), { type: 'command', command: { type: 'message', text: 'Скоро перезапуск' }, from: 'Мира' }), 'сообщение видно сразу и от кого')
    need((await say(admin, tv, { type: 'stop' })).status === 204, 'и остановить')
    const [why, stop] = [await screen.next('причина'), await screen.next('остановка')]
    need(why.command.type === 'message' && stop.command.type === 'stop', 'плеер узнал причину и остановился')
    const gone = await tv('POST', `/api/playback/${s.id}/progress`, { positionMs: 8000, state: 'playing' })
    need(gone.status === 410 && gone.json.error.code === 'playback_stopped', 'и сервер видео больше не отдаёт')
    need(same(sql(`SELECT string_agg(kind || ' ' || target, ', ' ORDER BY at) FROM audit WHERE kind LIKE 'device.%';`), 'device.message Зоя, device.stop Зоя'), 'в журнале — кому, но не что смотрел')

    // То же со страницы «Кто смотрит»
    const s2 = (await tv('POST', '/api/playback', { titleId: island.id, caps })).json
    need((await admin('POST', `/api/admin/playing/${s2.id}/message`, { text: 'Привет' })).status === 204 && (await screen.next('привет')).command.text === 'Привет', 'сообщение со страницы управления идёт сразу')
    need((await tv('POST', `/api/playback/${s2.id}/progress`, { positionMs: 10, state: 'playing' })).status === 204, 'и второй раз с отчётом не приходит')
    need((await admin('DELETE', `/api/admin/playing/${s2.id}`)).status === 204 && (await screen.next('почему')).command.type === 'message' && (await screen.next('стоп')).command.type === 'stop', 'остановка — тоже')

    // Команда с тайтлом, которого человеку не видно
    sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: zoya.id })
    need((await say(phone, tv, { type: 'open', titleId: harbor.id })).status === 404 && !screen.heard.length, 'скрытый тайтл не открыть и пультом')

    // Уведомления
    const fan = await listen(anya); const child = await listen(kid)
    for (const as of [anya, kid]) sql(`INSERT INTO user_titles (user_id, title_id, in_list, listed_at) VALUES (:'u', :'t', true, now()) ON CONFLICT (user_id, title_id) DO UPDATE SET in_list = true;`, { u: as.id, t: beacon.id })
    clip('series/Тихий маяк (2020)/Season 01/Тихий маяк S01E04.mkv')
    await api('POST', `/api/admin/libraries/${lib('series').id}/scan`)
    const news = await quick(() => fan.heard.find(m => m.type === 'notice'), 'уведомление', 60000)
    const listed = (await json(anya, '/api/notifications')).items[0]
    need(news.notice.id === listed.id && news.notice.text === listed.text && news.notice.text.includes('4') && news.notice.href, `уведомление пришло само: «${news.notice.title}. ${news.notice.text}»`)
    await sleep(300)
    need(!child.heard.length && fan.heard.filter(m => m.type === 'notice').length === 1, 'скрытое по возрасту не приходит, и повторов нет')

    // Доступ
    await admin('PATCH', `/api/admin/users/${anya.id}`, { blocked: true })
    const out = await quick(() => fan.heard.find(m => m.type === 'access'), 'конец доступа')
    need(out.code === 'blocked' && out.message && await quick(() => fan.closed, 'связь закрыта'), 'заблокированному сказано сразу, связь закрыта')
    await admin('PATCH', `/api/admin/users/${anya.id}`, { blocked: false })
    await phone('DELETE', `/api/me/devices/${tv.id}`)
    need((await quick(() => screen.heard.find(m => m.type === 'access'), 'вход закрыт')).code === 'session_closed' && await quick(() => screen.closed, 'связь закрыта'), 'закрытый вход теряет связь сразу')
    need(same(await players(phone), [['Телефон', 'ios', true]]), 'и пропадает из устройств')

    const upgrade = headers => new Promise((ok) => { const ws = new WebSocket(`${base.replace('http', 'ws')}/api/me/live`, { headers }); ws.addEventListener('open', () => { ws.close(); ok(true) }); ws.addEventListener('error', () => ok(false)) })
    need(!await upgrade({}) && !await upgrade({ cookie: `dc_session=${phone.token}`, origin: 'https://evil.example' }) && await upgrade({ cookie: `dc_session=${phone.token}`, origin: env.DALYCINEMA_PUBLIC_URL }), 'без входа и с чужой страницы связь не открыть')
  },

  async медиатеки() {
    const call = async (method, path, body) => { const r = await admin(method, path, body); if (r.status >= 400) throw new Error(`${method} ${path}: ${r.status} ${r.text}`); return r.json }
    const settled = () => until(() => Number(sql(`SELECT count(*) FROM jobs WHERE state <> 'failed' AND attempts = 0 OR state = 'running'`)) === 0, 60000, 'фоновые задачи')
    for (const d of ['shelf-a', 'shelf-b', 'away']) rmSync(join(media, d), { recursive: true, force: true })
    const [a, b] = ['shelf-a', 'shelf-b'].map(d => join(media, d))
    const lamp = clip('shelf-a/Лампа (2011)/Лампа (2011).mkv', { chapters: true })
    clip('shelf-b/Песок (2012)/Песок (2012).mkv')
    const note = put('shelf-b/Песок (2012)/Песок (2012).nfo', '<?xml version="1.0"?>\n<!-- рукой -->\n<movie><title>Песок</title><year>2012</year><plot>Старое.</plot><uniqueid type="kino">77</uniqueid><lockdata>false</lockdata></movie>')
    const lib = await call('POST', '/api/admin/libraries', { name: 'Полки', kind: 'movies', paths: [a, b], options: { writeNfo: true, chapterImages: true, refreshDays: 30 } })
    undo.unshift(async () => { await admin('DELETE', `/api/admin/libraries/${lib.id}`) })
    need(lib.path === a && same(lib.paths, [a, b]) && lib.options.writeNfo && lib.options.readNfo && lib.options.refreshDays === 30, 'две папки и настройки')
    const wrong = async (method, path, body) => { const r = await admin(method, path, body); return [r.status, r.json?.error?.field ?? r.json?.error?.code] }
    const here = `/api/admin/libraries/${lib.id}`
    need(same(await wrong('PATCH', here, { paths: [a, join(a, 'Лампа (2011)')] }), [400, 'paths.1']), 'вложенные папки — ошибка у папки')
    need(same(await wrong('PATCH', here, { paths: [a, join(media, 'movies')] }), [409, 'library_overlap']), 'чужая папка — пересечение')
    need(same(await wrong('PATCH', here, { paths: ['/etc'] }), [400, 'paths.0']), 'вне разрешённых корней нельзя')
    need(same(await wrong('PATCH', here, { options: { refreshDays: 0 } }), [400, 'options.refreshDays']) && same(await wrong('PATCH', here, { options: { цвет: 1 } }), [400, 'options.цвет']), 'ошибки настроек — у своих полей')

    const get = async title => (await json(admin, `/api/titles?library=${lib.id}`)).items.find(t => t.title === title)
    const [l, p] = await until(async () => { const x = [await get('Лампа'), await get('Песок')]; return x.every(Boolean) && x }, 60000, 'фильмы с двух полок')
    await settled()
    need(true, 'найдено в обеих папках')
    need(sql(`SELECT cardinality(chapter_images) FROM files WHERE path = :'p';`, { p: lamp }) === '3', 'кадр к каждой главе')
    const session = (await admin('POST', '/api/playback', { titleId: l.id, caps })).json
    need(session.chapters.length === 3 && (await fetch(`${base}${session.chapters[1].image}`)).status === 200, 'кадры видны в плеере')
    await admin('DELETE', `/api/playback/${session.id}`)

    const read = path => readFileSync(path, 'utf8')
    const own = lamp.replace('.mkv', '.nfo')
    need(existsSync(own) && read(own).includes('<title>Лампа</title>'), '.nfo записан рядом с видео')
    need(read(note).includes('<!-- рукой -->') && read(note).includes('type="kino">77<') && read(note).includes('<lockdata>false') && read(note).includes('<plot>Старое.</plot>'), 'чужие поля в .nfo на месте')
    await call('PATCH', `/api/admin/titles/${p.id}`, { overview: 'Правка с сайта <&>', tagline: 'Сыпется' })
    await settled()
    need(read(note).includes('<plot>Правка с сайта &lt;&amp;&gt;</plot>') && read(note).includes('<tagline>Сыпется</tagline>') && read(note).includes('kino'), 'правка с сайта попала в .nfo')
    writeFileSync(own, read(own).replace('<title>Лампа</title>', '<title>Лампа Б</title><sorttitle>Я лампа</sorttitle>'))
    await call('POST', `${here}/scan`)
    await until(async () => await get('Лампа Б'), 20000, 'правка .nfo')
    await settled()
    need(sql(`SELECT sort_title || ' ' || ('title' = ANY(nfo_locked)) || ' ' || ('genres' = ANY(nfo_locked)) FROM titles WHERE id = :'id';`, { id: l.id }) === 'Я лампа true false', 'из поправленного .nfo взяты и заперты только правки')
    const once = read(own)
    await call('POST', `${here}/scan`)
    await settled()
    need(once === read(own), 'повторный обход .nfo не меняет')

    // Диск отключили: на его месте пустая папка
    renameSync(b, join(media, 'away')); mkdirSync(b)
    clip('shelf-a/Ветер (2013)/Ветер (2013).mkv')
    await call('POST', `${here}/scan`)
    await until(() => get('Ветер'), 30000, 'новое на оставшейся полке')
    const failed = await until(() => sql(`SELECT error FROM jobs WHERE kind = 'scan' AND key = :'id' AND error IS NOT NULL;`, { id: lib.id }) || null, 20000, 'ошибка обхода')
    need(failed.includes('shelf-b') && failed.includes('диск'), 'обход говорит, какой папки нет')
    need((await json(admin, `/api/titles/${p.id}`)).available, 'фильмы отключённого диска остались в каталоге')
    rmSync(b, { recursive: true }); renameSync(join(media, 'away'), b)

    // Файл копируется дольше обхода, а обход никто не просит
    const whole = readFileSync(lamp)
    const slow = join(a, 'Волна (2014)/Волна (2014).mkv')
    mkdirSync(dirname(slow), { recursive: true }); writeFileSync(slow, '')
    const step = Math.ceil(whole.length / 12)
    for (let i = 0; i < 12; i++) {
      appendFileSync(slow, whole.subarray(i * step, (i + 1) * step))
      if (i === 4) await call('POST', `${here}/scan`)
      await sleep(700)
    }
    need(sql(`SELECT count(*) FROM files WHERE path = :'p';`, { p: slow }) === '0', 'недописанный файл в каталог не попал')
    await until(() => get('Волна'), 60000, 'слежение за папкой')
    need(sql(`SELECT size_bytes || ' ' || (probe_error IS NULL) FROM files WHERE path = :'p';`, { p: slow }) === `${whole.length} true`, 'дописанный появился сам и целиком')

    // Папку отдали другой медиатеке
    await admin('PUT', `/api/titles/${p.id}/rating`, { value: 1 })
    await call('PATCH', here, { paths: [a] })
    await until(async () => !(await json(admin, `/api/titles/${p.id}`)).available, 30000, 'папку убрали')
    need(existsSync(note), 'убранная папка на диске цела')
    const other = await call('POST', '/api/admin/libraries', { name: 'Другая полка', kind: 'movies', path: b })
    undo.unshift(async () => { await admin('DELETE', `/api/admin/libraries/${other.id}`) })
    const back = await until(async () => (await json(admin, `/api/titles?library=${other.id}`)).items[0], 30000, 'папка в другой медиатеке')
    need(back.id === p.id && back.title === 'Песок', 'папка перешла в другую медиатеку вместе с отметками')
    await settled()
  },
}

try {
  for (const [name, run] of Object.entries(parts)) {
    if (only.length && !only.includes(name)) continue
    console.log(`— ${name}`)
    await run()
  }
} catch (e) {
  console.log('✗', e.stack)
  process.exitCode = 1
} finally {
  for (const f of undo) await f()
}
