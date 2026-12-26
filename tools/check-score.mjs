#!/usr/bin/env node
// Оценка 1…10 и «нравится» на живом сервере: одно мнение в двух видах, последнее слово важнее, чужое видно только с разрешения.
// Тайтлы и люди вымышлены и после проверки убираются.
//   node tools/check-score.mjs [http://localhost:8500]
import { randomBytes } from 'node:crypto'
import { need, people, sql } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const tag = randomBytes(4).toString('hex')
const undo = []
const person = people(base, undo)
const [mira, lev, nika, far, kid] = ['Мира', 'Лев', 'Ника', 'Чужой', 'Ребёнок'].map(n => person(`${n} ${tag}`, 'viewer'))
const ok = (r, what) => { if (r.status >= 300) throw new Error(`${what}: ${r.status} ${r.text}`); return r.json }
const get = async (path, as = mira) => ok(await as('GET', path), path)
const put = async (path, body, as = mira) => ok(await as('PUT', path, body), path)

try {
  sql(`UPDATE users SET max_age = 12 WHERE id = :'id';`, { id: kid.id })
  // Своя полка мимо API: настоящую обход прочёл бы и счёл выдуманные файлы пропавшими
  const shelf = sql(`INSERT INTO libraries (name, kind, path) VALUES (:'n', 'movies', :'p') RETURNING id;`, { n: `Оценки ${tag}`, p: `/нет/${tag}` })
  undo.unshift(async () => { sql(`DELETE FROM libraries WHERE id = :'id';`, { id: shelf }) })
  const title = (name, kind, anime = false) => {
    const id = sql(`INSERT INTO titles (kind, anime, title, search_names, year, age_rating) VALUES (:'k', ${anime}, :'n', ARRAY[lower(:'n')], 2020, '18+') RETURNING id;`, { k: kind, n: `${name} ${tag}` })
    undo.unshift(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id }) })
    sql(`INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id) VALUES (:'l', :'p', 'video', 1, now(), 'matched', :'t');`, { l: shelf, p: `/нет/${tag}/${id}.mkv`, t: id })
    return id
  }
  const all = { фильм: title('Медный причал', 'movie'), сериал: title('Дом у шлюза', 'series'), аниме: title('Лунный трамвай', 'series', true) }
  const film = all['фильм']
  const card = async (id = film, as = mira) => { const t = await get(`/api/titles/${id}`, as); return `${t.liked} ${t.myScore}` }
  const score = (n, id = film, as = mira) => put(`/api/titles/${id}/score`, { score: n }, as)
  const thumb = (n, id = film, as = mira) => put(`/api/titles/${id}/rating`, { value: n }, as)

  for (const [what, id] of Object.entries(all)) {
    const m = await score(9, id)
    need(m.myScore === 9 && m.liked === 1 && await card(id) === '1 9', `${what}: девятка — это и «нравится»`)
    await score(null, id)
    need(await card(id) === '0 null', `${what}: оценку можно убрать`)
  }
  const seen = {}
  for (let n = 1; n <= 10; n++) seen[n] = (await score(n)).liked
  need(Object.values(seen).join() === '-1,-1,-1,-1,0,0,0,1,1,1', 'до четырёх — не нравится, от восьми — нравится, между ними — ни то ни другое')

  await thumb(-1)
  need(await card() === '-1 null', 'нажал «не нравится» после десятки — десятка снята')
  await score(9)
  need(await card() === '1 9', 'поставил девятку после «не нравится» — важнее девятка')
  await thumb(1)
  need(await card() === '1 9', '«нравится» девятке не противоречит — она осталась')
  await thumb(0)
  need(await card() === '0 null', 'снял «нравится» — ушла и девятка')
  await score(6)
  await thumb(0)
  need(await card() === '0 6', 'шестёрка о «нравится» ничего не говорит и остаётся')
  await thumb(1)
  need(await card() === '1 null', '«нравится» поверх шестёрки — новое слово вместо неё')
  await score(null)
  need(await card() === '0 null', '«Убрать оценку» снимает и «нравится»')
  for (const bad of [0, 11, 7.5, 'десять']) need((await mira('PUT', `/api/titles/${film}/score`, { score: bad })).status >= 400, `не оценка: ${bad}`)

  await score(8)
  const loved = async () => JSON.stringify(await get('/api/favorites')).includes(film)
  const filtered = async on => (await get(`/api/titles?liked=${on}&q=${tag}`)).items.some(t => t.id === film)
  need(await loved(), 'восьмёрка — в «Любимом»')
  need(await filtered(true) && !(await filtered(false)), 'и в фильтре «нравится»')
  await score(5)
  need(!(await loved()) && !(await filtered(true)) && await filtered(false), 'пятёрка — уже нет')

  // ─── Чужие оценки ───
  for (const f of [lev, nika]) sql(`INSERT INTO friendships (user_id, friend_id) VALUES (:'a', :'b'), (:'b', :'a');`, { a: mira.id, b: f.id })
  await score(9, film, lev)
  await score(4, film, nika)
  await score(1, film, far)
  const pals = async (as = mira) => (await get(`/api/titles/${film}/friends`, as)).map(f => `${f.name.split(' ')[0]} ${f.score} ${f.liked}`).sort().join()
  need(await pals() === 'Лев 9 1,Ника 4 -1', 'видны оценки друзей, а незнакомого — нет')
  sql(`UPDATE users SET settings = settings || '{"friendsSee": false}' WHERE id = :'id';`, { id: nika.id })
  need(await pals() === 'Лев 9 1', 'друг закрыл своё — его оценки больше нет')
  need(await pals(far) === '', 'без друзей чужих оценок не видно')
  need(await card() === '0 5' && await card(film, lev) === '1 9', 'оценка у каждого своя')
  need((await kid('PUT', `/api/titles/${film}/score`, { score: 9 })).status === 404 && (await kid('GET', `/api/titles/${film}/friends`)).status === 404, 'закрытое по возрасту не оценить и чужих оценок не увидеть')

  // ─── Прежние отметки ───
  sql(`UPDATE user_titles SET liked = -1, score = 9, score_by = 'import' WHERE user_id = :'u' AND title_id = :'t';`, { u: mira.id, t: film })
  need((await card()).startsWith('-1'), 'перенесённая оценка прямое слово не перебивает')
  console.log('Готово')
}
finally { for (const f of undo) await f() }
