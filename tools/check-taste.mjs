#!/usr/bin/env node
// Рекомендации вживую: смысл описаний, кандидаты из всего кино, свой порядок, обратная связь, знакомство, «Мой вкус»,
// подбор на компанию, доступ и возраст. Интернет не нужен: TMDB, AniList и хранилище моделей — свои, из kino.mjs.
// Запускает свой сервер на :8632 с базой dalycinema_check_taste; рабочая база не трогается. Нужен Postgres из `make up`.
//   cargo build -p dalycinema-server && DALYCINEMA_MODELS_DIR=<папка с моделью> node tools/check-taste.mjs [target/debug/dalycinema] [--measure]
// Без папки с моделью части про смысл пропускаются, о чём и сказано. --measure — только время витрины: так снимается «было» у прежней сборки.
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { catalog, serve } from './kino.mjs'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const measure = process.argv.includes('--measure')
const bin = resolve(process.argv.slice(2).find(a => !a.startsWith('--')) ?? join(root, 'target/debug/dalycinema'))
const own = process.env.DALYCINEMA_MODELS_DIR
const model = own && [own, join(own, 'multilingual-e5-small')].map(d => resolve(d)).find(d => existsSync(join(d, 'model.onnx')))
const base = 'http://localhost:8632'
const DB = 'dalycinema_check_taste'
const psql = (db, q) => execFileSync('docker', ['exec', '-i', 'dalycinema-dev-postgres-1', 'psql', '-U', 'dalycinema', '-d', db, '-qAt', '-v', 'ON_ERROR_STOP=1'], { input: q, stdio: ['pipe', 'pipe', 'pipe'], maxBuffer: 64 << 20 }).toString().trim()
const sql = q => psql(DB, q)
const lit = v => v === null || v === undefined ? 'NULL' : Array.isArray(v) ? `ARRAY[${v.map(lit)}]::text[]` : typeof v === 'number' ? String(v) : `'${String(v).replaceAll('\'', '\'\'')}'`
const sleep = ms => new Promise(r => setTimeout(r, ms))
let passed = 0
const failed = []
const need = (ok, what, saw = '') => { console.log(ok ? '✓' : '✗', what); if (ok) passed++; else { failed.push(what); if (saw !== '') console.log('   ', String(typeof saw === 'string' ? saw : JSON.stringify(saw)).slice(0, 900)) } }
async function until(check, ms, what) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(150)) { const v = await check(); if (v) return v }
  throw new Error(`не дождались: ${what}`)
}

// ─── Люди и запросы ───
const asker = headers => async (method, path, body, lang = 'ru') => {
  const r = await fetch(base + path, { method, headers: { ...headers, 'origin': base, 'accept-language': lang, ...(body === undefined ? {} : { 'content-type': 'application/json' }) }, body: body === undefined ? undefined : JSON.stringify(body) })
  const text = await r.text()
  let json = null
  try { json = JSON.parse(text) } catch { /* не JSON */ }
  return { status: r.status, text, json }
}
function person(name, { roles = 'viewer', age = null, libraries = null, settings = {} } = {}) {
  const id = sql(`INSERT INTO users (name, roles, max_age, library_ids, settings, last_seen_at) VALUES (${lit(name)}, '{${roles}}', ${lit(age)}, ${libraries ? `'{${libraries}}'` : 'NULL'}, ${lit(JSON.stringify(settings))}, now()) RETURNING id;`)
  const token = randomBytes(32).toString('base64url')
  sql(`INSERT INTO sessions (token_hash, user_id, name, platform, expires_at) VALUES (decode('${createHash('sha256').update(token).digest('hex')}', 'hex'), '${id}', 'Проверка', 'web', now() + interval '1 hour');`)
  const ask = asker({ authorization: `Bearer ${token}` })
  const get = async (path, lang) => { const r = await ask('GET', path, undefined, lang); if (r.status !== 200) throw new Error(`${name}: ${path}: ${r.status} ${r.text}`); return r.json }
  const send = async (method, path, body, want = 204) => { const r = await ask(method, path, body); if (r.status !== want) throw new Error(`${name}: ${method} ${path}: ${r.status} ${r.text}`); return r.json }
  return { id, name, ask, get, send }
}

// ─── Каталог сервера ───
const SHELVES = { a: '00000000-0000-7000-8000-00000000000a', b: '00000000-0000-7000-8000-00000000000b' }
/** Свои тайтлы с видео: часть вымышленного кино уже лежит на сервере. */
function own_titles(list, library = SHELVES.a) {
  const rows = list.map(t => `(${[t.kind, t.anime, t.title, [t.title.toLowerCase()], t.year, t.overview, t.runtime * 60000, t.rating, t.votes, `${t.age}+`, t.genres.map(g => NAMES[g]), t.words, [t.company], [t.country], t.id].map(v => typeof v === 'boolean' ? v : lit(v)).join(', ')}, now())`)
  sql(`INSERT INTO titles (kind, anime, title, search_names, year, overview, runtime_ms, rating, votes, age_rating, genres, keywords, studios, countries, tmdb_id, metadata_at) VALUES ${rows.join(',\n')};
    INSERT INTO people (name, key) VALUES ${[...new Set(list.map(t => t.by))].map(n => `(${lit(n)}, 'tmdb:${kino.person(n)}')`)} ON CONFLICT DO NOTHING;
    INSERT INTO credits (title_id, person_id, job) SELECT t.id, p.id, 'Режиссёр' FROM (VALUES ${list.map(t => `(${t.id}, ${lit(t.kind)}, ${lit(t.by)})`)}) v (tmdb, kind, name) JOIN titles t ON t.tmdb_id = v.tmdb AND t.kind = v.kind JOIN people p ON p.name = v.name ON CONFLICT DO NOTHING;
    INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) SELECT '${library}', '/kino/' || id || '.mkv', 'video', 1000000000, now(), 'matched', id, runtime_ms FROM titles WHERE tmdb_id = ANY('{${list.map(t => t.id)}}') AND kind = 'movie';
    INSERT INTO seasons (title_id, number) SELECT id, 1 FROM titles WHERE tmdb_id = ANY('{${list.map(t => t.id)}}') AND kind = 'series' ON CONFLICT DO NOTHING;
    INSERT INTO episodes (title_id, season, number, title, announced) SELECT id, 1, n, 'Серия ' || n, true FROM titles, generate_series(1, 4) n WHERE tmdb_id = ANY('{${list.map(t => t.id)}}') AND kind = 'series' ON CONFLICT DO NOTHING;
    INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) SELECT '${library}', '/kino/' || e.id || '.mkv', 'video', 500000000, now(), 'matched', e.title_id, t.runtime_ms FROM episodes e JOIN titles t ON t.id = e.title_id WHERE t.tmdb_id = ANY('{${list.map(t => t.id)}}') AND t.kind = 'series';
    INSERT INTO file_episodes SELECT f.id, e.id FROM files f JOIN episodes e ON f.path = '/kino/' || e.id || '.mkv' ON CONFLICT DO NOTHING;`)
}
const NAMES = { 28: 'боевик', 12: 'приключения', 16: 'мультфильм', 35: 'комедия', 80: 'криминал', 99: 'документальный', 18: 'драма', 10751: 'семейный', 14: 'фэнтези', 27: 'ужасы', 10402: 'музыка', 9648: 'детектив', 10749: 'мелодрама', 878: 'фантастика', 53: 'триллер', 10752: 'военный' }
const titleId = t => sql(`SELECT id FROM titles WHERE tmdb_id = ${t.id} AND kind = '${t.kind}';`)
/** Посмотрел: `share` — доля, `days` — сколько дней назад. */
const watched = (who, t, { share = 1, days = 1 } = {}) => sql(t.kind === 'movie'
  ? `INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms, watched, plays, updated_at) SELECT '${who.id}', id, ${share < 1 ? `(runtime_ms * ${share})::bigint` : 0}, runtime_ms, ${share >= 1}, 1, now() - interval '${days} days' FROM titles WHERE tmdb_id = ${t.id} AND kind = 'movie';`
  : `INSERT INTO watch_state (user_id, title_id, episode_id, watched, plays, updated_at) SELECT '${who.id}', t.id, e.id, true, 1, now() - interval '${days} days' FROM titles t JOIN episodes e ON e.title_id = t.id WHERE t.tmdb_id = ${t.id} AND t.kind = 'series' AND e.number <= ${Math.ceil(4 * share)};`)
const liked = (who, t, { value = 1, days = 1 } = {}) => sql(`INSERT INTO user_titles (user_id, title_id, liked, liked_at) SELECT '${who.id}', id, ${value}, now() - interval '${days} days' FROM titles WHERE tmdb_id = ${t.id} AND kind = '${t.kind}' ON CONFLICT (user_id, title_id) DO UPDATE SET liked = excluded.liked, liked_at = excluded.liked_at;`)

// ─── Сервер ───
const tmp = mkdtempSync(join(tmpdir(), 'dalycinema-taste-'))
const data = join(tmp, 'data')
mkdirSync(join(tmp, 'media'), { recursive: true })
const password = randomBytes(24).toString('hex')
const secret = randomBytes(32).toString('hex')
const kino = await serve({ list: catalog(measure ? 6000 : 360), models: model })
let output = ''
async function start(extra = {}) {
  const p = spawn(bin, { cwd: tmp, stdio: ['ignore', 'pipe', 'pipe'], env: { PATH: process.env.PATH, HOME: process.env.HOME, DALYCINEMA_DATABASE_URL: `postgres://dalycinema:dalycinema@localhost:5500/${DB}`, DALYCINEMA_PUBLIC_URL: base, DALYCINEMA_LISTEN: '127.0.0.1:8632',
    DALYCINEMA_DATA_DIR: data, DALYCINEMA_MEDIA_ROOTS: join(tmp, 'media'), DALYCINEMA_SECRET_KEY: secret, DALYCINEMA_ADMIN_PASSWORD: password, DALYCINEMA_TMDB_KEY: 'x', ...kino.env, ...extra } })
  p.stdout.on('data', d => { output += d })
  p.stderr.on('data', d => { output += d })
  await until(() => { if (p.exitCode !== null) throw new Error(`сервер не запустился: ${output.slice(-800)}`); return fetch(`${base}/api/health`).then(r => r.ok, () => false) }, 30_000, 'сервер поднялся')
  return p
}
const stop = async (p) => { if (p?.exitCode === null) { p.kill(); await new Promise(r => p.once('exit', r)) } }
psql('postgres', `DROP DATABASE IF EXISTS ${DB};`)
psql('postgres', `CREATE DATABASE ${DB};`)
const libraries = () => sql(`INSERT INTO libraries (id, name, kind, path) VALUES ('${SHELVES.a}', 'Кино', 'movies', '${join(tmp, 'media/a')}'), ('${SHELVES.b}', 'Дальняя полка', 'movies', '${join(tmp, 'media/b')}');`)
const by = (theme, kind = 'movie') => kino.list.filter(t => t.theme === theme && t.kind === kind)

/** Время витрины у зрителя с большой историей, в миллисекундах. */
async function clock(who, paths, times) {
  const all = []
  for (const p of paths) await who.get(p)
  for (let i = 0; i < times; i++) for (const p of paths) { const t = performance.now(); await who.get(p); all.push(performance.now() - t) }
  all.sort((a, b) => a - b)
  return { p50: all[Math.floor(all.length / 2)], p95: all[Math.floor(all.length * 0.95)] }
}

let server
try {
  server = await start()
  libraries()
  if (measure) {
    own_titles(kino.list.filter((_, i) => i % 6 === 0))
    const heavy = person('Зритель с историей')
    const mine = kino.list.filter((_, i) => i % 6 === 0).slice(0, 240)
    mine.forEach((t, i) => { if (i % 3 === 0) watched(heavy, t, { days: i }); if (i % 4 === 0) liked(heavy, t, { days: i }) })
    const task = await person('Админ', { roles: 'admin' }).ask('POST', '/api/admin/schedule/recommend/run')
    if (task.status < 300) await until(() => sql(`SELECT count(*) FROM schedule WHERE key = 'recommend' AND last_at IS NOT NULL;`) === '1', 120_000, 'кандидаты собраны')
    // Полный запас кандидатов с векторами: столько набирается на живом сервере за пару недель
    if (task.status < 300) {
      const rows = kino.list.filter((_, i) => i % 6 !== 0).map(t => `('tmdb', ${[t.id, t.kind].map(lit)}, ${t.anime}, ${[t.title, t.year, t.overview, t.rating, t.votes, `${t.age}+`, t.genres.map(g => NAMES[g]), t.words, [t.company], [t.country], t.runtime * 60000].map(lit).join(', ')}, ${lit(JSON.stringify([{ name: t.by, job: 'Режиссёр' }]))}::jsonb, '/p.jpg', now())`)
      sql(`INSERT INTO universe (source, external_id, kind, anime, title, year, overview, rating, votes, age_rating, genres, keywords, studios, countries, runtime_ms, people, poster, detailed_at) VALUES ${rows.join(',\n')} ON CONFLICT DO NOTHING;
        INSERT INTO meanings (title_id, model, text_hash, vector) SELECT t.id, m.model, '\\x00', m.v FROM titles t, LATERAL (SELECT 'проверка' AS model, ARRAY(SELECT random() - 0.5 + t.votes * 0 FROM generate_series(1, 384))::real[]::halfvec(384) AS v) m;
        INSERT INTO meanings (universe_id, model, text_hash, vector) SELECT u.id, m.model, '\\x00', m.v FROM universe u, LATERAL (SELECT 'проверка' AS model, ARRAY(SELECT random() - 0.5 + u.votes * 0 FROM generate_series(1, 384))::real[]::halfvec(384) AS v) m;`)
      await stop(server)
      server = await start()
    }
    const paths = ['all', 'movies', 'series', 'anime'].map(s => `/api/explore?section=${s}`)
    for (let i = 0; i < 3; i++) for (const p of paths) await heavy.get(p)
    const [first, page] = [await clock(heavy, paths, 40), await clock(heavy, ['/api/explore/for-you?section=all'], 40)]
    const other = [await clock(heavy, ['/api/onboarding'], 40).catch(() => null), await clock(heavy, ['/api/taste'], 40).catch(() => null)]
    // Самый дорогой случай: человек только что ответил, и всё о нём считается заново
    const again = []
    for (const t of kino.list.filter((_, i) => i % 6 === 1).slice(0, 20)) {
      if ((await heavy.ask('PUT', '/api/feedback', { external: { source: 'tmdb', id: t.id, kind: t.kind }, value: 'less' })).status !== 204) break
      const at = performance.now()
      await heavy.get(paths[0])
      again.push(performance.now() - at)
    }
    again.sort((a, b) => a - b)
    console.log(`своих тайтлов ${sql('SELECT count(*) FROM titles;')}; GET /api/explore: p50 ${first.p50.toFixed(0)} мс, p95 ${first.p95.toFixed(0)} мс; /api/explore/for-you: p50 ${page.p50.toFixed(0)} мс, p95 ${page.p95.toFixed(0)} мс`)
    if (other[0]) console.log(`кандидатов ${sql('SELECT count(*) FROM universe;')}; /api/onboarding: p95 ${other[0].p95.toFixed(0)} мс; /api/taste: p95 ${other[1].p95.toFixed(0)} мс; витрина сразу после ответа: p50 ${again[10].toFixed(0)} мс, худшее ${again.at(-1).toFixed(0)} мс`)
  } else await check()
} catch (e) { need(false, e.message, e.stack) } finally {
  await stop(server)
  const log = join(tmpdir(), 'dalycinema-taste.log')
  if (failed.length || process.env.KEEP_LOG) { writeFileSync(log, output); console.log(`Вывод сервера — ${log}`) }
  psql('postgres', `DROP DATABASE IF EXISTS ${DB};`)
  rmSync(tmp, { recursive: true, force: true })
  kino.close()
}
if (!measure) console.log(failed.length ? `Не прошло: ${failed.length} из ${passed + failed.length}` : `Прошло всё: ${passed}`)
process.exit(failed.length ? 1 : 0)

async function check() {
  // Свой каталог: каждый пятый тайтл, часть — в медиатеке, открытой не всем
  const mine = kino.list.filter((_, i) => i % 5 === 0)
  const far = mine.filter((_, i) => i % 7 === 3)
  own_titles(mine.filter(t => !far.includes(t)))
  own_titles(far, SHELVES.b)
  const own = new Map(mine.map(t => [`${t.kind}:${t.id}`, t]))
  const all = new Map(kino.list.map(t => [`${t.kind}:${t.id}`, t]))
  /** Тайтл по карточке: своя узнаётся по titleId */
  const known = new Map(sql(`SELECT id, kind || ':' || tmdb_id FROM titles;`).split('\n').map(l => l.split('|')))
  const of = c => all.get(c.titleId ? known.get(c.titleId) : `${c.kind}:${c.id}`) ?? kino.list.find(t => t.anime && t.id - 400000 === c.id)
  const target = c => c.titleId ? { titleId: c.titleId } : { external: { source: c.provider, id: c.id, kind: c.kind } }
  const names = list => list.map(c => c.title).join(', ')

  const admin = person('Ада Админ', { roles: 'admin' })
  const vera = person('Вера')
  const kid = person('Кирилл', { age: 12 })
  const guest = person('Глеб', { libraries: SHELVES.a })
  const boris = person('Борис', { settings: { companions: true } })
  const quiet = person('Тихон')
  const pick_own = (theme, n, kind = 'movie') => mine.filter(t => t.theme === theme && t.kind === kind && !far.includes(t)).slice(0, n)
  const loves = [...pick_own('space', 5), ...pick_own('robots', 4), ...pick_own('space', 2, 'series')]
  loves.forEach((t, i) => { watched(vera, t, { days: 3 + i }); if (i % 2 === 0) liked(vera, t, { days: 3 + i }) })
  const hates = pick_own('haunted', 2)
  hates.forEach(t => liked(vera, t, { value: -1, days: 5 }))
  const old = pick_own('robots', 6).slice(4)
  old.forEach(t => { watched(vera, t, { days: 500 }); liked(vera, t, { days: 500 }) })
  for (const who of [kid, guest]) pick_own('fairy', 4).forEach((t, i) => liked(who, t, { days: i + 1 }))
  pick_own('food', 5).forEach((t, i) => { watched(boris, t, { days: i + 1 }); liked(boris, t, { days: i + 1 }) })

  const run = async (key) => {
    const was = sql(`SELECT coalesce(max(last_at)::text, '') FROM schedule WHERE key = '${key}';`)
    await until(async () => !(await admin.get('/api/admin/schedule')).find(t => t.key === key).running, 60_000, `дело ${key} свободно`)
    await admin.ask('POST', `/api/admin/schedule/${key}/run`)
    await until(() => sql(`SELECT coalesce(max(last_at)::text, '') FROM schedule WHERE key = '${key}';`) !== was, 90_000, `дело ${key} сделано`)
  }
  // Первый проход мог начаться до появления людей
  await run('recommend')
  await run('recommend')
  const [found, bare] = sql(`SELECT count(*), count(*) FILTER (WHERE detailed_at IS NULL) FROM universe;`).split('|').map(Number)
  need(found > 150, `кандидаты из всего кино собраны: ${found}, без подробностей ${bare}`)
  need(sql(`SELECT count(*) FROM universe WHERE cardinality(keywords) > 0 AND jsonb_array_length(people) > 0 AND age IS NOT NULL;`) > 100, 'у кандидатов есть темы, люди и возраст')
  const asked = kino.asked.length
  await run('recommend')
  need(kino.asked.filter(a => a.includes('/recommendations')).length === new Set(kino.asked.filter(a => a.includes('/recommendations'))).size, 'об одном тайтле поставщика дважды не спрашивают', `${asked} → ${kino.asked.length}`)

  const shelf = (e, id) => e.shelves.find(s => s.id === id)
  const explore = (who, section = 'all', lang) => who.get(`/api/explore?section=${section}`, lang)
  // Мир пересобирается в фоне: ждём, пока в нём появятся собранные
  await until(async () => { const s = shelf(await explore(vera), 'for-you'); return s && s.items.some(c => !c.titleId) }, 40_000, 'советы не только из своего')

  // ─── Полки ───
  const e = await explore(vera)
  const mineShelf = shelf(e, 'for-you')
  const themes = mineShelf.items.map(c => of(c).theme)
  need(themes.filter(t => ['space', 'robots', 'mountain'].includes(t)).length >= 11, 'любителю космоса и роботов советуют их', themes.join(' '))
  need(new Set(themes).size > 2, 'но не только их', themes.join(' '))
  need(mineShelf.items.some(c => c.titleId) && mineShelf.items.some(c => !c.titleId), 'и своё, и то, чего на сервере нет')
  need(mineShelf.items.every(c => c.reason), 'у каждого совета есть причина', mineShelf.items.filter(c => !c.reason).map(c => c.title))
  console.log('   ', [...new Set(mineShelf.items.map(c => c.reason))].slice(0, 6).join(' | '))
  const seen = new Set([...loves, ...hates, ...old].map(t => t.id))
  need(!e.shelves.filter(s => ['for-you', 'because', 'mood', 'gems', 'unusual', 'evening'].includes(s.id)).some(s => s.items.some(c => seen.has(of(c).id))), 'виденного и отвергнутого среди советов нет')
  const director = mineShelf.items.filter(c => c.reason?.startsWith('Режиссёр: '))
  need(director.every(c => of(c).by === c.reason.slice(10) && [...loves, ...old].filter(t => t.by === of(c).by).length > 1), `режиссёр в причине — правда (${director.length})`)
  const because = mineShelf.items.filter(c => /^Потому что вам понравилось: /.test(c.reason ?? ''))
  need(because.every(c => [...loves, ...old].some(t => c.reason.includes(`«${t.title}»`))), `и понравившееся — тоже (${because.length})`)
  const parts = {}
  for (const c of mineShelf.items) { const k = of(c).title.split(':')[0].replace(/ \d+$/, ''); parts[k] = (parts[k] ?? 0) + 1 }
  need(Object.values(parts).every(n => n <= 2), 'не больше двух частей одной серии', parts)
  need(mineShelf.items.every(c => c.match === null || Number.isInteger(c.match) && c.match >= 0 && c.match <= 100), 'проценты — от 0 до 100')
  const part = mineShelf.items.filter(c => c.match !== null).map(c => c.match)
  need(part.length > 10, `проценты есть, когда вкус понятен: ${Math.min(...part)}…${Math.max(...part)}`)
  need(shelf(await explore(quiet), 'for-you') === undefined && (await explore(quiet)).shelves.every(s => s.items.every(c => c.match === null)), 'о ком ничего не известно, тому ничего и не обещают')
  const evening = shelf(e, 'evening')
  need(evening?.items.length >= 4 && evening.items.every(c => of(c).runtime <= 100 && of(c).kind === 'movie'), '«На один вечер» — фильмы не длиннее ста минут', evening?.items.map(c => of(c).runtime))
  need(!shelf(await explore(vera, 'movies'), 'evening'), 'на вкладке «Фильмы» её нет: длину там выбирают на своей полке')
  const gems = shelf(e, 'gems') ?? shelf(await explore(vera, 'movies'), 'gems')
  need(gems?.items.every(c => of(c).rating >= 7 && of(c).votes < 8000), '«Скрытые жемчужины» — хорошее и малоизвестное', gems?.items.map(c => `${of(c).rating}/${of(c).votes}`))
  const unusual = shelf(e, 'unusual')
  need(unusual?.items.every(c => !of(c).genres.includes(878) && of(c).rating >= 7), '«Вне привычного» — другие жанры с высокой оценкой', unusual?.items.map(c => of(c).theme))
  const again = await vera.get('/api/explore/again')
  need(again.items.length === old.length && again.items.every(c => old.some(t => t.id === of(c).id)), '«Давно не виделись» — любимое больше года назад', again)
  for (const [section, ok] of [['movies', t => t.kind === 'movie' && !t.anime], ['series', t => t.kind === 'series' && !t.anime], ['anime', t => t.anime]]) {
    const s = await explore(vera, section)
    need(s.shelves.length > 1 && s.shelves.every(x => x.items.every(c => ok(of(c)))), `раздел ${section} держится своего`)
  }
  const [forVera, forBoris] = [e, await explore(boris)].map(x => x.shelves.map(s => s.id).join(' '))
  need(forVera !== forBoris, 'порядок полок у каждого свой', `${forVera}\n    ${forBoris}`)
  need((await explore(vera, 'all', 'en')).shelves.find(s => s.id === 'for-you').items.some(c => /^(Because|Director|Your|Highly|Not your)/.test(c.reason ?? '')), 'причины — на языке человека')
  const long = await vera.get('/api/explore/for-you')
  need(long.items.length > 30 && long.items[0].title === mineShelf.items[0].title, `страница полки продолжает её: ${long.items.length}`)

  // ─── Доступ и возраст ───
  const every = x => x.shelves.flatMap(s => s.items).concat(x.spotlight)
  for (const [section] of [['all'], ['movies'], ['series'], ['anime']]) {
    const shown = every(await explore(kid, section)).map(of)
    need(shown.every(t => Number(t.age) <= 12), `ребёнку — только по возрасту (${section}: ${shown.length})`, shown.filter(t => Number(t.age) > 12).map(t => `${t.title} ${t.age}`))
  }
  need(shelf(await explore(kid), 'for-you')?.items.some(c => !c.titleId), 'и среди того, чего на сервере нет, ему есть что посоветовать', (await explore(kid)).shelves.map(s => `${s.id} ${s.items.map(c => (c.titleId ? '' : '+') + of(c).theme + of(c).age)}`).join('; '))
  const closed = new Set(far.map(t => t.id))
  const guestSees = [...every(await explore(guest)), ...(await guest.get('/api/explore/for-you')).items, ...(await guest.get('/api/onboarding')).items].map(of)
  need(!guestSees.some(t => closed.has(t.id)), 'закрытая медиатека не видна и в советах', guestSees.filter(t => closed.has(t.id)).map(t => t.title))

  // ─── Обратная связь ───
  const victim = mineShelf.items.find(c => !c.titleId)
  const local = mineShelf.items.find(c => c.titleId)
  for (const c of [victim, local]) {
    await vera.send('PUT', '/api/feedback', { ...target(c), value: 'hide' })
    const after = await explore(vera)
    need(!every(after).some(x => of(x).id === of(c).id), `«не показывать» действует сразу: ${c.title}`)
  }
  need(!JSON.stringify(await vera.get('/api/home')).includes(local.titleId), 'и на главной тоже')
  need((await vera.get(`/api/search?q=${encodeURIComponent(local.title)}`)).items?.some(t => t.id === local.titleId) ?? true, 'поиск при этом находит всё')
  await vera.send('PUT', '/api/feedback', { ...target(victim), value: null })
  need((await vera.get('/api/explore/for-you')).items.some(c => of(c).id === of(victim).id), 'передумал — вернулось')
  const share = async (theme) => (await vera.get('/api/explore/for-you')).items.slice(0, 20).filter(c => of(c).theme === theme).length
  const music = kino.list.filter(t => t.theme === 'music' && t.kind === 'movie' && !own.has(`movie:${t.id}`)).slice(0, 4)
  const before = await share('music')
  for (const t of music) await vera.send('PUT', '/api/feedback', { external: { source: 'tmdb', id: t.id, kind: 'movie' }, value: 'more' })
  await until(async () => await share('music') > before + 1, 40_000, '«больше такого» прибавляет похожее').then(async () => need(true, `«больше такого» прибавляет похожее: было ${before}, стало ${await share('music')}`))
  const like = shelf(await explore(vera), 'because')
  need(like && loves.some(t => like.title === `Похоже на «${t.title}»`), `«Похоже на…» — о том, что и правда смотрела: ${like?.title}`)
  for (const t of music) await vera.send('PUT', '/api/feedback', { external: { source: 'tmdb', id: t.id, kind: 'movie' }, value: 'less' })
  need(await share('music') <= before, `«меньше такого» убавляет: ${await share('music')}`)
  need((await vera.ask('PUT', '/api/feedback', { external: { source: 'nowhere', id: 1, kind: 'movie' }, value: 'more' })).status === 400, 'чужой поставщик — ошибка')
  need((await vera.ask('PUT', '/api/feedback', { ...target(victim), value: 'love' })).status === 400, 'неизвестный ответ — ошибка')
  const shut = sql(`SELECT id FROM titles WHERE tmdb_id = ${far[0].id} AND kind = '${far[0].kind}';`)
  need((await guest.ask('PUT', '/api/feedback', { titleId: shut, value: 'hide' })).status === 404, 'о закрытом тайтле ответить нельзя: его будто нет')

  // ─── Показы и итоги ───
  const shown = mineShelf.items.slice(3, 9).map((c, place) => ({ ...target(c), shelf: 'for-you', place, event: 'shown' }))
  await vera.send('POST', '/api/impressions', shown)
  await vera.send('POST', '/api/impressions', shown)
  await vera.send('POST', '/api/impressions', [{ ...shown[0], event: 'opened' }])
  need(sql(`SELECT count(*), count(opened_at) FROM impressions;`) === '6|1', 'показы пишутся без повторов', sql(`SELECT count(*), count(opened_at) FROM impressions;`))
  need((await vera.ask('POST', '/api/impressions', Array(101).fill(shown[0]))).status === 400, 'больше ста за раз — нет')
  need((await vera.ask('GET', '/api/admin/taste')).status === 403, 'управление — только администратору')
  const board = await admin.get('/api/admin/taste')
  need(board.quality.length === 8 && board.quality[7].shown === 6 && board.quality[7].opened === 1 && board.meaning.state === 'off' && ['off', 'learning', 'rules', 'on'].includes(board.network.state), 'администратор видит восемь недель, модель и сеть', board)

  // ─── Знакомство ───
  const meet = await quiet.get('/api/onboarding')
  const met = meet.items.map(of)
  need(meet.needed && meet.items.length === 30 && new Set(met.map(t => t.theme)).size >= 8 && new Set(met.map(t => t.kind)).size === 2, `знакомство: тридцать известных разных (тем ${new Set(met.map(t => t.theme)).size})`, met.map(t => t.theme))
  const war = meet.items.filter(c => ['war', 'detective'].includes(of(c).theme))
  await quiet.send('POST', '/api/onboarding', { liked: war.map(target), disliked: meet.items.filter(c => of(c).theme === 'food').map(target) })
  need(!(await quiet.get('/api/onboarding')).needed, 'второй раз не знакомимся')
  const hello = shelf(await explore(quiet), 'for-you')
  need(hello?.items.filter(c => ['war', 'detective', 'heist'].includes(of(c).theme)).length >= 8, 'и советы сразу по ответам', hello?.items.map(c => of(c).theme))
  await kid.send('POST', '/api/onboarding', { liked: [], disliked: [] })
  need(!(await kid.get('/api/onboarding')).needed, 'знакомство можно пропустить')

  // ─── Мой вкус ───
  const taste = await vera.get('/api/taste')
  const facet = (t, key) => t.facets.find(f => f.key === key)
  need(taste.signals >= 10 && facet(taste, 'genre:фантастика')?.share > 0.4 && taste.facets.some(f => f.kind === 'theme' && f.name === 'Космос') && taste.facets.some(f => f.kind === 'mood'), 'портрет: жанры, темы и настроения', taste.facets.map(f => `${f.key} ${f.share.toFixed(2)}`).join(', '))
  need(taste.people.some(p => p.name === 'Лев Самарин' && p.role === 'Режиссёр' && p.count > 1) && taste.decades.length > 0 && taste.notes.length > 0, 'люди, десятилетия и заметки', { people: taste.people, notes: taste.notes })
  need(taste.facets.every(f => f.share >= 0 && f.share <= 1 && f.examples.every(c => of(c))), 'доли и примеры на месте')
  console.log('   ', taste.notes.join(' | '))
  const scifi = async () => (await vera.get('/api/explore/for-you')).items.slice(0, 20).filter(c => of(c).genres.includes(878)).length
  const full = await scifi()
  const quieted = await vera.send('PATCH', `/api/taste/facets/${encodeURIComponent('genre:фантастика')}`, { muted: true }, 200)
  const less = await scifi()
  need(facet(quieted, 'genre:фантастика').muted && less < full / 2, `выключенная грань тише: фантастики было ${full}, стало ${less}`)
  need(!(await vera.get('/api/explore/for-you')).items.some(c => c.reason === 'Ваш жанр: фантастика'), 'и причиной её не называют')
  await vera.send('PATCH', `/api/taste/facets/${encodeURIComponent('genre:фантастика')}`, { muted: false }, 200)
  need(await scifi() === full, 'включили — как было')
  need((await vera.ask('PATCH', '/api/taste/facets/whatever', { muted: true })).status === 404, 'неизвестной грани нет')

  // ─── Что посмотреть ───
  const pick = async (who, body) => (await who.send('POST', '/api/pick', body, 200)).items
  const three = await pick(vera, {})
  need(three.length === 3 && three.every(c => c.reason && !seen.has(of(c).id)), 'три совета с причинами', three.map(c => `${c.title}: ${c.reason}`))
  const next = await pick(vera, { skip: three.map(target) })
  need(next.length === 3 && !next.some(c => three.some(t => of(t).id === of(c).id)), '«Ещё варианты» — другие')
  const brisk = await pick(vera, { minutes: 90, kind: 'movie', mood: 'light' })
  need(brisk.length > 0 && brisk.every(c => of(c).runtime <= 90 && of(c).kind === 'movie' && ['food', 'music', 'romance', 'fairy'].includes(of(c).theme)), 'время, вид и настроение соблюдены', brisk.map(c => `${of(c).theme} ${of(c).runtime}`))
  need((await pick(vera, { available: true })).every(c => c.available), '«что есть» — только с видео')
  need((await pick(kid, {})).every(c => Number(of(c).age) <= 12), 'и здесь возраст')
  const people = await vera.get('/api/pick/people')
  need(JSON.stringify(people) === JSON.stringify([{ id: boris.id, name: 'Борис' }]), 'в компанию — только кто разрешил, и только имя', people)
  need((await vera.ask('POST', '/api/pick', { withUsers: [quiet.id] })).status === 404 && (await vera.ask('POST', '/api/pick', { withUsers: ['00000000-0000-7000-8000-000000000123'] })).status === 404, 'кто не разрешил — того будто нет')
  const hisFilms = pick_own('food', 5)
  const both = await pick(vera, { withUsers: [boris.id] })
  need(both.length === 3 && !both.some(c => seen.has(of(c).id) || hisFilms.some(t => t.id === of(c).id)), 'на двоих: ни один этого не видел', both.map(c => `${c.title}: ${c.reason}`))
  need(!both.some(c => hisFilms.some(t => c.reason?.includes(t.title))), 'чужой вкус в причине не раскрыт', both.map(c => c.reason))
  const kidAge = sql(`UPDATE users SET settings = '{"companions": true}' WHERE id = '${kid.id}' RETURNING 1;`)
  need(kidAge && (await pick(vera, { withUsers: [kid.id] })).every(c => Number(of(c).age) <= 12), 'с ребёнком — по его возрасту')
  for (const bad of [{ mood: 'evil' }, { kind: 'game' }, { minutes: -5 }]) need((await vera.ask('POST', '/api/pick', bad)).status === 400, `ошибка в запросе: ${JSON.stringify(bad)}`)
  const words = await pick(vera, { text: 'пекарня в родном городке' })
  need(words.length > 0 && of(words[0]).theme === 'food', 'по словам находит и без модели', words.map(c => c.title))
  await vera.send('PATCH', '/api/me/settings', { companions: true }, 200)
  need((await boris.get('/api/pick/people')).some(p => p.name === 'Вера'), 'разрешение даётся в своих настройках')

  // ─── Ключи API ───
  const key = await admin.send('POST', '/api/admin/keys', { name: 'Табло', scopes: ['read'] }, 200).catch(() => admin.send('POST', '/api/admin/keys', { name: 'Табло', scopes: ['read'] }, 201))
  const robot = asker({ authorization: `Bearer ${key.key ?? key.token ?? key.secret}` })
  need((await robot('GET', '/api/admin/taste')).status === 200 && (await robot('POST', '/api/admin/taste/train')).status === 403, 'ключ чтения видит состояние, но не управляет')
  need((await Promise.all(['/api/taste', '/api/onboarding', '/api/pick/people'].map(p => robot('GET', p)))).every(r => r.status === 403), 'личное ключам закрыто')

  // ─── Модель смысла ───
  need(JSON.stringify(await vera.get('/api/search/meaning?q=космос')) === '{"items":[],"ready":false}', 'без модели поиск по описанию честно не готов', await vera.get('/api/search/meaning?q=космос'))
  if (model) await meanings({ admin, vera, kid, guest, explore, shelf, of, target, closed, names })
  else console.log('– модели нет: части про смысл пропущены (DALYCINEMA_MODELS_DIR)')

  // ─── У каждого своё ───
  const twins = [person('Инга'), person('Марк')]
  pick_own('space', 4).forEach((t, i) => liked(twins[0], t, { days: i + 1 }))
  pick_own('food', 4).forEach((t, i) => liked(twins[1], t, { days: i + 1 }))
  const list = async who => (await who.get('/api/explore/for-you')).items.slice(0, 20)
  const [hers, his] = [await list(twins[0]), await list(twins[1])]
  const common = hers.filter(c => his.some(x => of(x).id === of(c).id)).length
  need(common <= 4 && hers.filter(c => of(c).theme === 'space').length > 5 && his.filter(c => of(c).theme === 'food').length > 5, `разные вкусы — разные советы: общих ${common} из 20`, `${hers.map(c => of(c).theme)}\n    ${his.map(c => of(c).theme)}`)
  // Оценка: чем выше, тем больше похожего, и видно это в следующем же ответе
  const [tune, ...songs] = pick_own('music', 3)
  const songsNow = async () => (await twins[1].get('/api/explore/for-you')).items.slice(0, 30).filter(c => of(c).theme === 'music').length
  const at = {}
  let slow = 0
  for (const score of [null, 3, 7, 10]) {
    for (const t of [tune, ...songs]) await twins[1].send('PUT', `/api/titles/${titleId(t)}/score`, { score }, 200)
    const t0 = Date.now()
    at[score ?? 'нет'] = await songsNow()
    slow = Math.max(slow, Date.now() - t0)
  }
  need(at[10] > at[7] && at[7] > at[3] && at[3] <= at['нет'], `сила оценки: музыки среди тридцати советов — без оценки ${at['нет']}, тройка ${at[3]}, семёрка ${at[7]}, десятка ${at[10]}; ответ за ${slow} мс`, at)
  need(JSON.stringify(await list(twins[0])) === JSON.stringify(hers), 'отметки одного не меняют советы другого')

  // ─── Начать заново ───
  const history = sql(`SELECT count(*) FROM watch_state WHERE user_id = '${vera.id}';`)
  await vera.send('DELETE', '/api/taste')
  const empty = await vera.get('/api/taste')
  need(empty.signals === 0 && empty.facets.length === 0 && sql(`SELECT count(*) FROM watch_state WHERE user_id = '${vera.id}';`) === history, 'начать заново: вкус пуст, история на месте', empty)
  need((await vera.get('/api/onboarding')).items.every(c => !seen.has(of(c).id)), 'виденное виденным и осталось')

  // ─── Сеть вкуса ───
  // Зрители смотрят всё подряд, но старое бросают: о годе правила ничего не знают, эту привычку может заметить только сеть
  const crowd = Array.from({ length: 9 }, (_, i) => person(`Зритель ${i + 1}`))
  sql(`SELECT setseed(0.17);
    CREATE TEMP TABLE plan AS SELECT u.id AS user_id, t.id AS title_id, t.runtime_ms, now() - make_interval(secs => (random() * 420 + 2) * 86400) AS at, random() < CASE WHEN t.year < 1996 THEN 0.08 ELSE 0.92 END AS done
      FROM users u, titles t WHERE u.name LIKE 'Зритель %' AND t.kind = 'movie';
    INSERT INTO watch_log (id, user_id, title_id, platform, watched_ms, completed, started_at, ended_at) SELECT uuidv7(), user_id, title_id, 'web', CASE WHEN done THEN runtime_ms ELSE runtime_ms / 6 END, done, at, at + interval '2 hours' FROM plan;
    INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms, watched, plays, updated_at) SELECT user_id, title_id, CASE WHEN done THEN 0 ELSE runtime_ms / 6 END, runtime_ms, done, done::int, at + interval '2 hours' FROM plan;`)
  const aged = async () => {
    const all = []
    for (const p of crowd) all.push(...(await p.get('/api/explore/for-you?section=movies')).items.slice(0, 20).map(c => of(c).year < 1996))
    return all.filter(Boolean).length / all.length
  }
  const byRules = await aged()
  await admin.send('POST', '/api/admin/taste/train', undefined, 202)
  const net = await until(async () => { const n = (await admin.get('/api/admin/taste')).network; return n.versions.length && n.state !== 'learning' && n }, 60_000, 'сеть обучена')
  need(net.state === 'on' && (await crowd[0].get('/api/taste')).network === 'on', `сеть нашла привычку и включилась сама: ${net.active?.network?.toFixed(2)} против ${net.active?.rules?.toFixed(2)}`, net)
  const byNet = await aged()
  need(byNet < byRules * 0.6, `и витрина это учла: старых фильмов было ${Math.round(byRules * 100)} %, стало ${Math.round(byNet * 100)} %`)

  // Теперь у каждого своя привычка: одни бросают старое, другие — новое. Сеть общая, а поправка к ней у каждого своя
  sql(`DELETE FROM watch_log; DELETE FROM watch_state; SELECT setseed(0.29);
    CREATE TEMP TABLE plan AS SELECT u.id AS user_id, t.id AS title_id, t.runtime_ms, now() - make_interval(secs => (random() * 420 + 2) * 86400) AS at,
      random() < CASE WHEN (t.year < 1996) = (right(u.name, 1)::int % 2 = 1) THEN 0.08 ELSE 0.92 END AS done
      FROM users u, titles t WHERE u.name LIKE 'Зритель %' AND t.kind = 'movie' AND random() < 0.9;
    INSERT INTO watch_log (id, user_id, title_id, platform, watched_ms, completed, started_at, ended_at) SELECT uuidv7(), user_id, title_id, 'web', CASE WHEN done THEN runtime_ms ELSE runtime_ms / 6 END, done, at, at + interval '2 hours' FROM plan;
    INSERT INTO watch_state (user_id, title_id, position_ms, duration_ms, watched, plays, updated_at) SELECT user_id, title_id, CASE WHEN done THEN 0 ELSE runtime_ms / 6 END, runtime_ms, done, done::int, at + interval '2 hours' FROM plan;`)
  await admin.send('POST', '/api/admin/taste/train', undefined, 202)
  const split = await until(async () => { const n = (await admin.get('/api/admin/taste')).network; return n.versions[0].version > net.versions[0].version && n.state !== 'learning' && n }, 60_000, 'сеть обучена на разных привычках')
  const share_old = async (odd) => {
    const years = []
    for (const p of crowd.filter(p => Number(p.name.at(-1)) % 2 === (odd ? 1 : 0))) years.push(...(await p.get('/api/explore/for-you?section=movies')).items.slice(0, 20).map(c => of(c).year < 1996))
    return years.filter(Boolean).length / years.length
  }
  const [dislikes, likes] = [await share_old(true), await share_old(false)]
  need(split.state === 'on' && likes > dislikes + 0.2, `привычки разные — и советы разные: старого у тех, кто его бросает, ${Math.round(dislikes * 100)} %, у остальных ${Math.round(likes * 100)} %; поправка ${split.active?.personal ? 'включена' : 'не нужна'}, сеть ${split.active?.network?.toFixed(2)} против ${split.active?.rules?.toFixed(2)}`, split)
  const blank = person('Новенькая')
  const first = await blank.get('/api/explore?section=movies')
  need(!shelf(first, 'for-you') && first.shelves.every(x => x.items.every(c => c.match === null)), 'новому человеку — общее хорошее, а не чужие привычки', first.shelves.map(x => x.id))

  // ─── Без TMDB ───
  await stop(server)
  sql('DELETE FROM universe; DELETE FROM universe_asked;')
  server = await start({ DALYCINEMA_TMDB_KEY: '' })
  const poor = await explore(boris)
  need(!poor.enabled && shelf(poor, 'for-you')?.items.length >= 4, 'без ключа TMDB советы — из своего и аниме', poor.shelves.map(s => `${s.id} ${s.items.length}`))
}

async function meanings({ admin, vera, kid, guest, explore, shelf, of, closed, names }) {
  const state = async () => (await admin.get('/api/admin/taste')).meaning
  const files = () => existsSync(join(data, 'models')) ? readdirSync(join(data, 'models'), { recursive: true }).filter(f => /\.(onnx|json|part)$/.test(f)) : []
  kino.models = 'bad'
  need((await admin.ask('POST', '/api/admin/taste/model')).status === 202, 'модель включают кнопкой')
  const bad = await until(async () => { const m = await state(); return m.state === 'error' && m }, 60_000, 'ошибка скачивания')
  need(/контрольная сумма/.test(bad.error) && files().length === 0, 'не те байты: ошибка и никаких следов', { bad, files: files() })
  kino.models = 'cut'
  const from = kino.asked.length
  await admin.send('POST', '/api/admin/taste/model', undefined, 202)
  const loading = await until(async () => { const m = await state(); return m.state !== 'error' && m }, 5000, 'снова скачивает')
  need(['downloading', 'indexing'].includes(loading.state) && loading.sizeBytes === 135_429_554, 'состояние и размер видны', loading)
  const ready = await until(async () => { const m = await state(); if (m.state === 'error') throw new Error(m.error); return m.state === 'ready' && m }, 240_000, 'модель готова')
  need(kino.asked.slice(from).some(a => / bytes=\d+-$/.test(a)), 'обрыв продолжен с того же места')
  need(ready.titles === ready.total && ready.total > 200 && files().length === 2, `описания посчитаны: ${ready.titles}`, { ready, files: files() })
  const find = (who, q, lang) => who.get(`/api/search/meaning?q=${encodeURIComponent(q)}`, lang)
  await until(async () => (await find(vera, 'космонавт на чужой планете')).items.length > 0, 40_000, 'мир с векторами собран')
  for (const [q, theme] of [
    ['парень застрял один на Марсе и выращивает картошку', 'space'], ['ночью в пустом особняке кто-то ходит', 'haunted'], ['повар возит еду в грузовике по стране', 'food'],
    ['a chef loses his job and starts a food truck', 'food'], ['андроид не знает, человек ли он', 'robots'], ['старики решили ограбить банк', 'heist'], ['лижник застряг у горах після лавини', 'mountain'],
  ]) {
    const r = await find(vera, q)
    const top = r.items.slice(0, 5).map(c => of(c).theme)
    need(r.ready && top.filter(t => t === theme).length >= 3, `«${q}» → ${theme} (${r.items.length})`, `${top.join(' ')} — ${names(r.items.slice(0, 5))}`)
  }
  const said = await find(vera, 'повар возит еду в фургоне')
  need(said.items.every(c => /^(В описании|Близко по смыслу)/.test(c.reason)), 'и сказано почему', said.items.map(c => c.reason))
  const nonsense = await find(vera, 'налоговая декларация за третий квартал')
  // У маленькой модели посторонний запрос иногда так же близок к чему-нибудь, как верный: совсем пусто не обещаем
  need(nonsense.items.length <= 5, `на постороннее отвечает немногим: ${nonsense.items.length}`, nonsense.items.map(c => `${c.title}: ${c.reason}`))
  need((await find(kid, 'ночью в пустом особняке кто-то ходит')).items.every(c => Number(of(c).age) <= 12), 'возраст действует и в поиске')
  need(!(await find(guest, 'старики решили ограбить банк')).items.some(c => closed.has(of(c).id)), 'и доступ к медиатекам')
  const mood = shelf(await explore(vera), 'mood') ?? shelf(await explore(vera, 'movies'), 'mood')
  need(mood && /^Похоже по настроению на «/.test(mood.title), `полка по настроению: ${mood?.title}`, mood)
  const text = await vera.send('POST', '/api/pick', { text: 'что-то про горы и снег, чтобы дух захватывало' }, 200)
  need(text.items.length && of(text.items[0]).theme === 'mountain', '«Что посмотреть» понимает описание', text.items.map(c => c.title))
  // Изменилось одно описание — пересчитывается одно
  const [id, made] = sql(`SELECT title_id, made_at FROM meanings WHERE title_id IS NOT NULL ORDER BY title_id LIMIT 1;`).split('|')
  const rest = sql(`SELECT md5(string_agg(made_at::text, ',' ORDER BY made_at)) FROM meanings WHERE title_id IS DISTINCT FROM '${id}';`)
  await admin.send('PATCH', `/api/admin/titles/${id}`, { overview: 'Смотритель маяка разводит пчёл и пишет письма китам.' }, 200)
  await until(() => { const now = sql(`SELECT made_at FROM meanings WHERE title_id = '${id}';`); return now && now !== made }, 90_000, 'новое описание посчитано')
  need(rest === sql(`SELECT md5(string_agg(made_at::text, ',' ORDER BY made_at)) FROM meanings WHERE title_id IS DISTINCT FROM '${id}';`), 'пересчитано только изменившееся')
  await admin.send('DELETE', '/api/admin/taste/model')
  need(files().length === 0 && sql('SELECT count(*) FROM meanings;') === '0' && (await state()).state === 'off' && !(await find(vera, 'космос')).ready, 'выключили: ни файлов, ни векторов')
  need((await explore(vera)).shelves.some(s => s.id === 'for-you'), 'а рекомендации работают')
  need(sql(`SELECT count(*) FROM audit WHERE kind IN ('meaning.on', 'meaning.off');`) === '3', 'в журнале действий всё это есть')
  // Готовая модель владельца включается, но не удаляется
  await stop(server)
  server = await start({ DALYCINEMA_MODELS_DIR: own })
  await admin.send('POST', '/api/admin/taste/model', undefined, 202)
  await until(async () => ['indexing', 'ready'].includes((await state()).state), 20_000, 'готовая модель включена')
  await admin.send('DELETE', '/api/admin/taste/model')
  need(files().length === 0 && existsSync(join(model, 'model.onnx')), 'модель владельца на месте')
}
