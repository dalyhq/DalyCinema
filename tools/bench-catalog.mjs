// Каталог на 20 000 тайтлов: сколько отвечают фильтры, числа к ним и полный выбор. База — отдельная и пустая: iso.sh.
// node tools/bench-catalog.mjs [http://localhost:8500]
import { client, need, people, sql, until } from './lab.mjs'

const base = process.argv[2] ?? 'http://localhost:8500'
const undo = []
const api = await client(base)
if (Number(sql('SELECT count(*) FROM titles')) < 20000) {
  console.time('заполнение')
  sql(`BEGIN;
    INSERT INTO studios (name) SELECT 'Студия ' || i FROM generate_series(1, 40) i ON CONFLICT DO NOTHING;
    INSERT INTO titles (kind, anime, title, search_names, year, rating, age_rating, status, genres, studios, countries, keywords, release_date, added_at, tmdb_id)
    SELECT CASE WHEN i % 5 < 3 THEN 'movie' ELSE 'series' END, i % 7 = 0,
      chr(1040 + i % 32) || 'ымышленный тайтл ' || i, ARRAY['вымышленный тайтл ' || i], 1950 + i % 76, (i % 100) / 10.0,
      (ARRAY['0+','6+','12+','16+','18+',NULL])[1 + i % 6], CASE WHEN i % 5 >= 3 THEN (ARRAY['Ended','Returning Series'])[1 + i % 2] END,
      ARRAY(SELECT DISTINCT 'Жанр ' || (i * k * 7 + k) % 25 FROM generate_series(1, 3) k), ARRAY(SELECT DISTINCT 'Кинокомпания ' || (i * k * 13 + k) % 900 FROM generate_series(1, 2) k),
      ARRAY['Страна ' || i % 40], ARRAY(SELECT DISTINCT 'тег ' || (i * k * 31 + k * k) % 4000 FROM generate_series(1, 12) k),
      make_date(1950 + i % 76, 1 + i % 12, 1), now() - i * interval '1 minute', 900000000 + i
    FROM generate_series(1, 20000) i;
    INSERT INTO episodes (title_id, season, number, title, announced) SELECT id, 1, n, 'Серия ' || n, true FROM titles, generate_series(1, 10) n WHERE kind = 'series';
    INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms)
      SELECT (SELECT id FROM libraries WHERE kind = 'movies'), '/bench/' || id || '.mkv', 'video', 4000000000 + right(tmdb_id::text, 5)::bigint * 1000, now(), 'matched', id, 6000000 FROM titles WHERE kind = 'movie';
    INSERT INTO files (library_id, path, kind, size_bytes, mtime, state, title_id, duration_ms)
      SELECT (SELECT id FROM libraries WHERE kind = 'series'), '/bench/' || e.id || '.mkv', 'video', 900000000, now(), 'matched', e.title_id, 1500000 FROM episodes e;
    INSERT INTO file_episodes SELECT f.id, e.id FROM files f JOIN episodes e ON f.path = '/bench/' || e.id || '.mkv';
    INSERT INTO tracks (file_id, idx, kind, codec, width, height, hdr) SELECT id, 0, 'video', 'hevc', (ARRAY[3840,1920,1280,640])[1 + abs(hashtext(title_id::text)) % 4], (ARRAY[2160,1080,720,480])[1 + abs(hashtext(title_id::text)) % 4], CASE WHEN abs(hashtext(title_id::text)) % 4 = 0 THEN 'hdr10' END FROM files;
    INSERT INTO tracks (file_id, idx, kind, codec, lang, studio_id) SELECT f.id, n, 'audio', 'aac', (ARRAY['ru','en','uk'])[n], CASE WHEN n = 1 THEN s.id END
      FROM files f CROSS JOIN generate_series(1, 3) n JOIN (SELECT id, row_number() OVER () - 1 AS r FROM studios) s ON s.r = abs(hashtext(f.title_id::text)) % 40;
    INSERT INTO tracks (file_id, idx, kind, codec, lang) SELECT id, 4, 'subtitle', 'subrip', 'ru' FROM files;
    COMMIT; ANALYZE;`)
  console.timeEnd('заполнение')
}
// Файлов на диске нет, и разбор папок пометил бы их пропавшими. Папку, которой нет целиком, он не трогает
sql('UPDATE libraries SET path = \'/bench/\' || kind WHERE path NOT LIKE \'/bench/%\';')
await until(async () => !(await api('GET', '/api/admin/libraries')).json.some(l => l.scanning), 60_000, 'папки разобраны')
sql('UPDATE files SET missing = false WHERE missing;')
console.time('сводка целиком')
await api('GET', '/api/titles?limit=1')
console.timeEnd('сводка целиком')
sql('ANALYZE;')
const viewer = people(base, undo)('Зритель', 'viewer')
sql(`UPDATE users SET max_age = 16, library_ids = ARRAY(SELECT id FROM libraries) WHERE id = :'id';
  INSERT INTO watch_state (user_id, title_id, episode_id, watched, plays) SELECT :'id', title_id, id, true, 1 FROM episodes ORDER BY id LIMIT 10000 ON CONFLICT DO NOTHING;`, { id: viewer.id })
const ask = async path => { const r = await viewer('GET', path); if (r.status !== 200) throw new Error(`${path}: ${r.status} ${r.text}`); return r }
let [worst, shelves] = [0, 0]
try {
  for (const path of ['titles', 'titles/facets', 'titles/ids'])
    for (const q of ['', 'kind=series', 'genres=Жанр 3,Жанр 5&countries=Страна 7,Страна 8', 'tags=тег 100&resolution=4k', 'studios=Кинокомпания 5&audioLang=ru&hdr=true', 'yearFrom=1990&yearTo=2010&ageRatings=12%2B,16%2B',
      'unplayed=true', 'inProgress=true', 'watched=true', 'sort=played', 'sort=plays&watched=false', 'sort=title&letter=Б', 'status=ended&sort=size', 'subLang=ru&sort=critic', 'q=тайтл 15', 'withoutGenres=Жанр 3,Жанр 5', 'dubbed=true&minutesTo=90', 'minutesFrom=90&unplayed=true&sort=rating']) {
      const url = `/api/${path}?${q.split('&').map(p => { const i = p.indexOf('='); return i < 0 ? p : p.slice(0, i + 1) + encodeURIComponent(p.slice(i + 1).replace('%2B', '+')) }).join('&')}`
      const times = []
      for (let i = 0; i < 6; i++) { const t = performance.now(); await ask(url); times.push(performance.now() - t) }
      const mid = times.slice(1).sort((a, b) => a - b)[2]
      worst = Math.max(worst, mid)
      console.log(`${mid.toFixed(0).padStart(5)} мс  ${path}?${q}`)
    }
  // Двадцать своих полок разом — столько можно завести одному человеку
  for (let i = 0; i < 20; i++) { const r = await viewer('POST', '/api/shelves', { title: `Полка ${i}`, section: 'movies', source: 'server', query: `genres=${encodeURIComponent(`Жанр ${i}`)}&unplayed=true&dubbed=true&sort=${['rating', 'added', 'random'][i % 3]}` }); if (r.status !== 200) throw new Error(r.text) }
  const times = []
  for (let i = 0; i < 6; i++) { const t = performance.now(); const { json } = await ask('/api/shelves/rows?on=movies'); times.push(performance.now() - t); if (json.length !== 20 || !json.some(r => r.items.length === 20)) throw new Error(`полки пусты: ${json.map(r => r.items.length)}`) }
  shelves = times.slice(1).sort((a, b) => a - b)[2]
  console.log(`${shelves.toFixed(0).padStart(5)} мс  двадцать своих полок`)
} finally { for (const f of undo) await f() }
need(worst < 100, `любой ответ быстрее 100 мс: худший ${worst.toFixed(0)}`)
need(shelves < 300, `двадцать своих полок разом — за ${shelves.toFixed(0)} мс`)
