#!/usr/bin/env node
// Сервер отвечает на языке спросившего: обходит все адреса из маршрутов по-английски и по-украински, верными и негодными запросами,
// и ищет в ответах русские слова. Всё содержимое базы здесь латиницей, поэтому кириллица в английском ответе — непереведённая фраза.
// Пишет в базу, поэтому только на отдельной.
//   node tools/check-language.mjs [http://localhost:8500]
import { randomBytes } from 'node:crypto'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { need, people, root, sql } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const undo = []
const tag = randomBytes(3).toString('hex')
const me = await people(base, undo)(`Mira ${tag}`, 'admin')
const CYR = /[А-Яа-яЁё]/
// Значения отбора (рядом с ними — имена),
// имена от людей и самой проверки, список запрещённых слов чата и работа людей в правке: её переводит сайт
const MINE = /Проверка|Фильмы|Сериалы|Владелец|^\.chatWords|^\.people\.job|^\.(genres|countries)\.value/

// Адреса — прямо из кода: новый маршрут проверится сам
const routes = new Map()
const read = (dir) => {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const f = join(dir, e.name)
    if (e.isDirectory()) read(f)
    else if (f.endsWith('.rs')) for (const m of readFileSync(f, 'utf8').matchAll(/\.route\(\s*"(\/api\/[^"]+)",([\s\S]*?)\)\s*(?=\.|$|;|\n)/g)) {
      const how = [...m[2].matchAll(/\b(get|post|put|patch|delete)\(/g)].map(x => x[1].toUpperCase())
      routes.set(m[1], new Set([...routes.get(m[1]) ?? [], ...how]))
    }
  }
}
read(join(root, 'crates/server/src'))

try {
  const id = sql(`INSERT INTO titles (kind, title, sort_title, year, overview, genres, countries, original_lang) VALUES ('movie', :'t', :'t', 2001, 'A pier.', '{Драма,Фантастика}', '{Япония}', 'en') RETURNING id;`, { t: `Salt Pier ${tag}` })
  undo.push(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id }) })
  sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id) SELECT (SELECT id FROM libraries WHERE kind = 'movies' LIMIT 1), '/language/' || :'id', 'video', 1, now(), 'matched', :'id';`, { id })
  sql(`INSERT INTO people (key, name) VALUES (:'k', 'Ada Pier') ON CONFLICT DO NOTHING; INSERT INTO credits (title_id, person_id, job, ord) SELECT :'id', id, 'Режиссёр', 0 FROM people WHERE key = :'k';`, { id, k: `lab:${tag}` })
  undo.push(async () => { sql(`DELETE FROM people WHERE key = :'k';`, { k: `lab:${tag}` }) })
  const nobody = '00000000-0000-0000-0000-000000000001'
  const SKIP = /oidc|logout|\/live|\/restart|\/ws|events|\/backup|\/transfer|\/shutdown|\/auth\/(demo|local)|\/me$|\/meaning|\/learn|\/export/
  const found = new Map()
  let asked = 0, refused = 0
  const look = (v, at, where) => {
    if (typeof v === 'string') { if (CYR.test(v) && !MINE.test(`${at}: ${v}`)) found.set(`${at}: ${v}`, where) }
    else if (v && typeof v === 'object') for (const [k, x] of Object.entries(v)) look(x, Array.isArray(v) ? at : `${at}.${k}`, where)
  }
  const ask = async (method, path, body) => {
    const r = await me(method, path, body, { 'accept-language': 'en' })
    asked++
    if (r.status >= 400) refused++
    if (r.json) look(r.json, '', `${method} ${path}`)
    return r
  }
  const jobs = []
  for (const [path, how] of routes) {
    if (SKIP.test(path)) continue
    for (const x of path.includes('{') ? [id, nobody, 'x'] : ['']) {
      const p = path.replace(/\{[^}]+\}/g, x)
      if (how.has('GET')) jobs.push(['GET', p], ['GET', `${p}?period=x&year=x&sort=x&kind=x&season=x`])
      // Негодные тела: сервер обязан отказать и сказать почему
      for (const m of ['POST', 'PUT', 'PATCH']) if (how.has(m) && x !== id) jobs.push([m, p, {}], [m, p, '{'], [m, p, { name: '', url: 'x', kind: 'x', title: '', path: 'x', titleId: nobody, value: 99, score: 99, status: 'x', roles: ['x'], query: '', items: ['x'], ids: [nobody] }])
    }
  }
  await Promise.all(Array.from({ length: 6 }, async () => { for (let j; (j = jobs.shift());) await ask(...j).catch(e => console.log('  нет ответа:', j[0], j[1], e.message)) }))
  for (const [v, where] of found) console.log(`  по-русски: ${v}  (${where})`)
  need(asked > 300 && refused > 100, `спросили ${asked} раз, отказов ${refused}`)
  need(!found.size, 'в английских ответах нет русских слов')

  const card = async l => (await me('GET', `/api/titles/${id}`, undefined, { 'accept-language': l })).json
  const [en, uk, r] = [await card('en'), await card('uk'), await card('ru')]
  need(en.genres.join() === 'Drama,Sci-Fi' && uk.genres.join() === 'Драма,Фантастика' && r.genres.join() === 'Драма,Фантастика', 'жанры на языке спросившего')
  need(JSON.stringify(en).includes('"Japan"') && JSON.stringify(uk).includes('"Японія"'), 'страны тоже')
  need(JSON.stringify(en).includes('"Director"') && JSON.stringify(r).includes('"Режиссёр"'), 'и работа людей')
  // Среди запросов был и осмотр папок, а такого файла на диске нет
  sql(`UPDATE files SET missing = false WHERE title_id = :'id';`, { id })
  for (const g of ['Drama', 'Драма', 'драма']) {
    const got = (await me('GET', `/api/titles?genre=${encodeURIComponent(g)}`, undefined, { 'accept-language': 'en' })).json
    need(got.items.some(t => t.id === id), `отбор понимает «${g}»`)
  }
  const no = async l => (await me('GET', `/api/titles/${nobody}`, undefined, { 'accept-language': l })).json.error.message
  need(await no('en') === 'not found' && await no('ru') === 'не найдено' && !/[ыэъё]/.test(await no('uk')), 'отказ на языке спросившего')
  const m = await fetch(`${base}/api/auth/methods`).then(x => x.json())
  need(m.language && (await me('GET', '/api/me')).json.language === m.language, `сервер называет язык библиотеки: ${m.language}`)
}
finally { for (const f of undo) await f() }
