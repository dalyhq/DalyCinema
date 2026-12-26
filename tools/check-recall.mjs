#!/usr/bin/env node
// «Напомнить, что было» на живом сервере, без интернета и видео: последние досмотренные серии и ни слова о том, что дальше.
// Нужен psql. Всё созданное убирается.
//   node tools/check-recall.mjs [http://localhost:8500]
import { randomUUID } from 'node:crypto'
import { client, need, people, sql } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const undo = []
const person = people(base, undo)
let failed = false
try {
  const api = await client(base)
  const library = name => { const id = sql(`INSERT INTO libraries (name, kind, path) VALUES (:'n', 'series', '/check/' || :'n') RETURNING id;`, { n: name }); undo.push(async () => { sql(`DELETE FROM libraries WHERE id = :'id';`, { id }) }); return id }
  const [open, shut] = ['Проверка памяти', 'Закрытая память'].map(library)

  /** Сериал: `seasons` — сколько серий в каждом сезоне, `told` — есть ли у серии описание. В описании и названии — метка серии. */
  const tale = (s, n) => `рассказ-${s}-${n}-конец`
  const name = (s, n) => `название-${s}-${n}-конец`
  const show = (title, seasons, { told = () => true, lib = open, kind = 'series' } = {}) => {
    const id = sql(`INSERT INTO titles (kind, title, search_names, age_rating, metadata_at) VALUES (:'k', :'t', ARRAY[lower(:'t')], '16+', now()) RETURNING id;`, { t: title, k: kind })
    undo.unshift(async () => { sql(`DELETE FROM titles WHERE id = :'id';`, { id }) })
    const eps = {}
    for (const [s, count] of Object.entries(seasons)) {
      sql(`INSERT INTO seasons (title_id, number) VALUES ('${id}', ${s}) ON CONFLICT DO NOTHING;`)
      for (let n = 1; n <= count; n++) {
        const e = eps[`${s}-${n}`] = sql(`INSERT INTO episodes (title_id, season, number, title, overview) VALUES ('${id}', ${s}, ${n}, :'t', nullif(:'o', '-')) RETURNING id;`, { t: name(s, n), o: told(+s, n) ? tale(s, n) : '-' })
        sql(`WITH f AS (INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms) VALUES ('${lib}', '/check/${e}.mkv', 'video', 1000, now(), 'matched', '${id}', 1500000) RETURNING id)
          INSERT INTO file_episodes SELECT id, '${e}' FROM f;`)
      }
    }
    return { id, eps }
  }
  /** Досмотрел или, если дано место, начал серию `ago` дней назад */
  const saw = (who, s, ep, ago, position) => sql(`INSERT INTO watch_state (user_id, title_id, episode_id, watched, position_ms, duration_ms, plays, updated_at)
    VALUES ('${who.id}', '${s.id}', '${s.eps[ep]}', ${position == null}, ${position ?? 0}, 1500000, 1, now() - interval '${ago} days') ON CONFLICT (user_id, title_id, episode_id) DO UPDATE SET watched = excluded.watched OR watch_state.watched, position_ms = excluded.position_ms, updated_at = excluded.updated_at;`)
  const recall = (who, s) => who('GET', `/api/titles/${s.id}/recall`)
  const flag = async (who, s) => (await who('GET', `/api/titles/${s.id}`)).json.target?.recall
  const codes = r => r.json.episodes.map(e => `${e.season}-${e.number}`).join(' ')
  /** Каких серий касается ответ — по меткам в описаниях и названиях */
  const told = r => [...new Set([...r.text.matchAll(/рассказ-(\d+-\d+)-конец/g)].map(m => m[1]))].sort().join(' ')
  const named = r => [...new Set([...r.text.matchAll(/название-(\d+-\d+)-конец/g)].map(m => m[1]))].sort().join(' ')

  const [anya, boris] = ['Проверка: Аня', 'Проверка: Борис'].map(n => person(n, 'viewer'))
  const show1 = show('Проверочная обсерватория', { 0: 1, 1: 6, 2: 4 })

  // ─── Ничего не смотрели ───
  need((await recall(anya, show1)).status === 404 && await flag(anya, show1) === null, 'не смотрел — вспоминать нечего, кнопки нет')
  saw(anya, show1, '1-1', 40, 300_000)
  need((await recall(anya, show1)).status === 404 && await flag(anya, show1) === null, 'первую серию только начал — тоже')

  // ─── Остановился посреди серии ───
  for (let n = 1; n <= 5; n++) saw(anya, show1, `1-${n}`, 30 - n)
  saw(anya, show1, '1-6', 20, 690_000)
  const mid = await recall(anya, show1)
  need(mid.status === 200 && codes(mid) === '1-5 1-4 1-3 1-2', 'четыре последние досмотренные, последняя — первой')
  need(mid.json.target.state === 'resume' && mid.json.target.episode === 6 && mid.json.target.positionMs === 690_000 && mid.json.target.episodeTitle === name(1, 6), 'место остановки: серия и минута')
  need(told(mid) === '1-2 1-3 1-4 1-5', 'описания начатой серии и следующих в ответе нет')
  const days = (Date.now() - Date.parse(await flag(anya, show1))) / 86_400_000
  need(Math.abs(days - 20) < 0.1, 'на странице — когда смотрел в последний раз')
  const shelf = (await anya('GET', '/api/home')).json.shelves.find(s => s.kind === 'continue')
  need(shelf.items.find(i => i.title.id === show1.id).target.recall, 'и на карточке «Продолжить»')

  // ─── Новый сезон ───
  saw(anya, show1, '1-6', 19)
  const next = await recall(anya, show1)
  need(codes(next) === '1-6 1-5 1-4 1-3' && next.json.target.season === 2 && next.json.target.episode === 1 && next.json.target.state === 'next', 'перед новым сезоном — чем закончился прошлый')
  need(told(next) === '1-3 1-4 1-5 1-6' && named(next) === '1-3 1-4 1-5 1-6' && next.json.target.episodeTitle === null, 'ни описания, ни названия следующей серии')

  // ─── У каждого — своё ───
  need((await recall(boris, show1)).status === 404, 'чужой просмотр другому не виден')
  saw(boris, show1, '1-1', 1)
  saw(boris, show1, '1-2', 0.5)
  const his = await recall(boris, show1)
  need(codes(his) === '1-2 1-1' && told(his) === '1-1 1-2' && his.json.target.episode === 3, 'второй видит только свои две серии')
  need(codes(await recall(anya, show1)) === '1-6 1-5 1-4 1-3', 'у первой всё по-прежнему')

  // ─── Пересматривает с начала ───
  for (const s of ['2-1', '2-2', '2-3', '2-4']) saw(boris, show1, s, 0.4)
  saw(boris, show1, '1-3', 0.1, 60_000)
  need(told(await recall(boris, show1)) === '1-1 1-2', 'вернулся к третьей серии — о следующих молчим, даже если он их видел')
  for (const n of [3, 4, 5, 6]) saw(boris, show1, `1-${n}`, 0.01 * (7 - n))
  need((await anya('PUT', `/api/titles/${show1.id}/watched`, { watched: true })).status === 204 && (await recall(anya, show1)).status === 404, 'посмотрел всё, что есть, — возвращаться не к чему')

  // ─── Описания есть не у всех ───
  const mute = show('Немая обсерватория', { 1: 4 }, { told: () => false })
  for (const e of ['1-1', '1-2']) saw(anya, mute, e, 30)
  need((await recall(anya, mute)).status === 404 && await flag(anya, mute) === null, 'описаний нет — и функции нет')
  const half = show('Полунемая обсерватория', { 1: 5 }, { told: (_, n) => n !== 2 && n !== 4 })
  for (const n of [1, 2, 3, 4]) saw(anya, half, `1-${n}`, 10 - n)
  need(codes(await recall(anya, half)) === '1-4 1-3 1-1', 'последняя — и без описания, остальные молчаливые пропущены')

  // ─── Файлы досмотренного убрали ───
  sql(`UPDATE files SET missing = true WHERE path = '/check/${half.eps['1-3']}.mkv' OR path = '/check/${half.eps['1-4']}.mkv';`)
  const gone = await recall(anya, half)
  need(codes(gone) === '1-4 1-3 1-1' && gone.json.episodes[0].available === false, 'файлов уже нет — вспомнить всё равно можно, пересмотреть нельзя')

  // ─── Доступ ───
  const film = show('Проверочный фильм', {}, { kind: 'movie' })
  need((await recall(anya, film)).status === 404 && (await anya('GET', `/api/titles/${randomUUID()}/recall`)).status === 404, 'у фильма и неизвестного тайтла — 404')
  const secret = show('Закрытая обсерватория', { 1: 3 }, { lib: shut })
  saw(anya, secret, '1-1', 1)
  need((await recall(anya, secret)).status === 200, 'пока медиатека открыта — видно')
  await api('PATCH', `/api/admin/users/${anya.id}`, { libraryIds: [open] })
  need((await recall(anya, secret)).status === 404 && (await recall(anya, half)).status === 200, 'медиатеку закрыли — 404, остальное на месте')
  await api('PATCH', `/api/admin/users/${anya.id}`, { maxAge: 12 })
  need((await recall(anya, half)).status === 404, 'старше возраста зрителя — 404')
  need((await fetch(`${base}/api/titles/${half.id}/recall`)).status === 401, 'без входа — 401')
} catch (e) { failed = true; console.error('✗', e.message) }
for (const f of undo) await f().catch(e => { failed = true; console.error('✗ уборка:', e.message) })
process.exit(failed ? 1 : 0)
