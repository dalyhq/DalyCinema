// Вымышленное кино для проверок: ответы в форме TMDB, AniList и хранилища моделей, без интернета. Все тайтлы и люди придуманы.
import { createReadStream, statSync } from 'node:fs'
import http from 'node:http'
import { join } from 'node:path'

const GENRES = { 28: 'боевик', 12: 'приключения', 16: 'мультфильм', 35: 'комедия', 80: 'криминал', 99: 'документальный', 18: 'драма', 10751: 'семейный', 14: 'фэнтези', 36: 'история', 27: 'ужасы', 10402: 'музыка', 9648: 'детектив', 10749: 'мелодрама', 878: 'фантастика', 53: 'триллер', 10752: 'военный' }
const TV = { 10759: 'Боевик и Приключения', 16: 'мультфильм', 35: 'комедия', 80: 'криминал', 99: 'документальный', 18: 'драма', 10751: 'семейный', 9648: 'детектив', 10765: 'НФ и Фэнтези' }

/** Темы: жанры, ключевые слова, режиссёры, слова для названий и описаний. Описания внутри темы близки по смыслу, между темами — нет. */
const THEMES = [
  { key: 'space', genres: [878, 12], words: ['space', 'survival', 'astronaut', 'stranded'], by: ['Ада Корвин', 'Лев Самарин'], names: ['Красная пустыня', 'Орбита Гелиос', 'Тихий спутник', 'Последний скафандр', 'Станция Восход', 'Пыль на стекле'],
    who: ['Инженер', 'Бортовой врач', 'Пилот', 'Ботаник экспедиции'], does: ['остаётся один на чужой планете', 'теряет связь с кораблём на орбите', 'застревает на покинутой космической станции'], then: ['и учится выращивать овощи под куполом', 'и считает кислород до прихода спасателей', 'и чинит передатчик из обломков посадочного модуля'] },
  { key: 'haunted', genres: [27, 53], words: ['haunted house', 'ghost', 'supernatural'], by: ['Марта Вяземская', 'Егор Тьма'], names: ['Дом у маяка', 'Чужие шаги', 'Комната без окон', 'Шёпот на лестнице', 'Старая усадьба', 'Не открывай'],
    who: ['Семья', 'Молодая пара', 'Вдова с сыном', 'Реставратор'], does: ['переезжает в старый дом на краю посёлка', 'получает в наследство заброшенную усадьбу', 'снимает на зиму пустующий особняк'], then: ['и по ночам кто-то ходит в запертой комнате', 'и находит в подвале дневник прежних жильцов', 'и видит в зеркалах тех, кто здесь умер'] },
  { key: 'detective', genres: [80, 9648], words: ['detective', 'murder', 'investigation'], by: ['Олег Протасов', 'Ингрид Саар'], names: ['Ночная смена', 'Дело о синем плаще', 'Свидетель', 'Мокрый асфальт', 'Одиннадцатый этаж', 'Тихий омут'],
    who: ['Следователь', 'Два детектива', 'Частный сыщик', 'Бывший полицейский'], does: ['ищет пропавшего свидетеля накануне суда', 'расследует убийство в портовом городе', 'возвращается к нераскрытому делу двадцатилетней давности'], then: ['и понимает, что улики подбросил кто-то из своих', 'и за одну ночь обходит всех подозреваемых', 'и находит связь между жертвами'] },
  { key: 'food', genres: [35, 10751], words: ['cooking', 'restaurant', 'feel-good'], by: ['Нино Арделли', 'Соня Клёнова'], names: ['Кухня на колёсах', 'Соль и перец', 'Бабушкин рецепт', 'Пекарня на углу', 'Второе блюдо', 'Обед на двоих'],
    who: ['Повар', 'Молодая пекарша', 'Владелец кафе', 'Кулинарный критик'], does: ['теряет ресторан и покупает фургон с едой', 'открывает крохотную пекарню в родном городке', 'спорит с соседом, чей суп вкуснее'], then: ['и вместе с сыном колесит по стране, продавая бутерброды', 'и мирит за большим столом всю семью', 'и случайно побеждает на городском конкурсе пирогов'] },
  { key: 'romance', genres: [10749, 18], words: ['love', 'seaside', 'letters'], by: ['Элен Моро', 'Тимур Асланов'], names: ['Письма с причала', 'Лето без тебя', 'Два билета', 'Прилив', 'Голос в трубке', 'Осенний вальс'],
    who: ['Учительница музыки', 'Молодой архитектор', 'Почтальон', 'Девушка из большого города'], does: ['встречает на берегу моря старую любовь', 'влюбляется в незнакомца по письмам', 'случайно меняется чемоданами с попутчиком'], then: ['и за одно лето решает, где ей жить дальше', 'и боится признаться до самого отъезда', 'и находит его спустя десять лет'] },
  { key: 'war', genres: [10752, 18], words: ['war', 'soldier', 'sacrifice'], by: ['Павел Гранин', 'Ханна Вольф'], names: ['Высота 114', 'Переправа', 'Последний эшелон', 'Рота связи', 'Мост на рассвете', 'Зимний фронт'],
    who: ['Молодой солдат', 'Санитарка', 'Командир роты', 'Связист'], does: ['держит переправу под обстрелом', 'пробирается через линию фронта с донесением', 'выводит раненых из окружения'], then: ['и теряет почти всех товарищей', 'и отказывается выполнить бессмысленный приказ', 'и спасает чужого ребёнка'] },
  { key: 'heist', genres: [28, 80], words: ['heist', 'robbery', 'con artist'], by: ['Рэй Донован-Кук', 'Алиса Ветрова'], names: ['Сейф номер семь', 'Золотой рейс', 'Чистая работа', 'Команда мечты', 'Ложный след', 'Казино Фортуна'],
    who: ['Старый взломщик', 'Команда аферистов', 'Водитель', 'Бывшая фокусница'], does: ['собирает друзей ради последнего ограбления банка', 'готовит кражу бриллианта из музея', 'угоняет поезд с золотом'], then: ['и обнаруживает, что один из них предатель', 'и всё идёт не по плану с первой минуты', 'и обводит вокруг пальца владельца казино'] },
  { key: 'robots', genres: [878, 18], words: ['artificial intelligence', 'robot', 'philosophical', 'dystopia'], by: ['Кэйт Нордстрём', 'Лев Самарин'], names: ['Машина помнит', 'Протокол Ева', 'Город без имени', 'Нулевой закон', 'Электрические сны', 'Копия'],
    who: ['Программистка', 'Домашний робот', 'Андроид-следователь', 'Учёный'], does: ['создаёт искусственный разум, который задаёт вопросы о душе', 'просыпается с чужими воспоминаниями', 'живёт в городе, где всё решает алгоритм'], then: ['и сомневается, человек ли он сам', 'и просит не выключать его', 'и пишет закон, которого машины боятся'] },
  { key: 'mountain', genres: [12, 53], words: ['mountain', 'survival', 'snow'], by: ['Бьёрн Эклунд', 'Ада Корвин'], names: ['Лавина', 'Северный склон', 'Белая мгла', 'Перевал', 'Верёвка', 'Семь тысяч метров'],
    who: ['Альпинистка', 'Проводник', 'Группа туристов', 'Лётчик'], does: ['застревает в горах после схода лавины', 'терпит крушение среди ледников', 'идёт к вершине вопреки прогнозу'], then: ['и делит последнюю банку консервов', 'и спускается вниз со сломанной ногой', 'и слышит голоса в метели'] },
  { key: 'music', genres: [10402, 35], words: ['band', 'concert', 'feel-good'], by: ['Соня Клёнова', 'Джо Берри'], names: ['Гараж', 'Третий аккорд', 'Хор на четвёртом', 'Турне', 'Последняя пластинка', 'Громче'],
    who: ['Школьный учитель', 'Барабанщица', 'Забытая рок-группа', 'Уличный скрипач'], does: ['собирает хор из жильцов одного подъезда', 'отправляется в турне на старом автобусе', 'записывает альбом в гараже'], then: ['и находит друзей там, где не ждал', 'и играет главный концерт в пустом зале', 'и возвращает себе песню, которую украли'] },
  { key: 'nature', genres: [99], words: ['wildlife', 'nature documentary', 'ocean'], by: ['Эмма Ларсен', 'Иван Полозов'], names: ['Год волка', 'Под парусом кита', 'Лес просыпается', 'Реки мира', 'Крылья', 'Тайна рифа'],
    who: ['Съёмочная группа', 'Биолог', 'Капитан судна', 'Лесник'], does: ['целый год следует за стаей волков', 'погружается к коралловым рифам', 'наблюдает за перелётом журавлей'], then: ['и снимает то, чего не видел никто', 'и показывает, как меняется климат', 'и считает выживших птенцов'] },
  { key: 'fairy', genres: [14, 10751], words: ['magic', 'fairy tale', 'friendship'], by: ['Элен Моро', 'Гай Финч'], names: ['Лесная стража', 'Дракон под кроватью', 'Ключ от зимы', 'Город облаков', 'Рыжая ведьма', 'Дверь в июль'],
    who: ['Девочка', 'Младший брат', 'Ученик волшебника', 'Маленький дракон'], does: ['находит дверь в волшебную страну', 'случайно превращает город в игрушечный', 'дружит с ведьмой из соседнего леса'], then: ['и возвращает людям украденную зиму', 'и учится не бояться темноты', 'и мирит два враждующих королевства'] },
]
const ANIME = [
  { key: 'school', genres: [16, 35], ani: ['Comedy', 'Slice of Life'], words: ['school', 'friendship', 'slice of life'], by: ['Аки Мори'], names: ['Клуб пустой крыши', 'После уроков', 'Кружок звездочётов'], latin: ['Yane no Kurabu', 'Houkago no Hoshi', 'Hoshizora Bu'], jp: ['屋根のクラブ', '放課後の星', '星空部'], who: ['Старшеклассница'], does: ['вступает в школьный кружок, где никого нет'], then: ['и понемногу собирает вокруг себя друзей'] },
  { key: 'samurai', genres: [16, 28], ani: ['Action', 'Drama'], words: ['samurai', 'revenge', 'sword'], by: ['Дзюн Като'], names: ['Клинок дождя', 'Дорога ронина', 'Чёрный журавль'], latin: ['Ame no Yaiba', 'Rounin no Michi', 'Kuro no Tsuru'], jp: ['雨の刃', '浪人の道', '黒の鶴'], who: ['Странствующий самурай'], does: ['ищет убийцу своего учителя'], then: ['и по дороге учит сироту держать меч'] },
]
const ISO = { США: 'US', Франция: 'FR', Япония: 'JP' }
/** Каждый второй сериал уже завершён */
export const ended = t => t.i % 2 === 0
const LABEL = ['0', '6', '12', '16', '18']

/** Каталог: `size` фильмов и `size / 2` сериалов по темам и ещё немного аниме. Одинаковый при каждом запуске. */
export function catalog(size = 720) {
  const all = []
  const make = (kind, t, i, anime = false) => {
    const pick = (list, k) => list[Math.floor(i / k) % list.length]
    const n = Math.floor(i / t.names.length)
    const id = (kind === 'movie' ? 100000 : 500000) + (anime ? 50000 : 0) + all.length
    // Каждый тринадцатый — почти неизвестный, но хвалёный
    const gem = i % 13 === 5
    return {
      id, kind, theme: t.key, anime, i, title: n ? `${pick(t.names, 1)} ${n + 1}: ${['Возвращение', 'Начало', 'Другой берег', 'Эхо', 'Рассвет'][n % 5]}` : pick(t.names, 1),
      original: anime ? pick(t.jp, 1) + (n ? ` ${n + 1}` : '') : `${t.key} ${id}`, latin: anime ? pick(t.latin, 1) + (n ? ` ${n + 1}` : '') : null,
      overview: `${pick(t.who, 1)} ${pick(t.does, 2)}, ${pick(t.then, 3)}.`, genres: t.genres, ani: t.ani, words: t.words, by: pick(t.by, 2),
      cast: [`Артист ${t.key} ${i % 5}`, `Артист ${t.key} ${i % 7 + 5}`], company: `Студия ${t.key} ${i % 3}`, country: ['США', 'Франция', 'Япония'][anime ? 2 : i % 2],
      year: 2026 - (i * 7) % 60, rating: gem ? 8.3 : 5.5 + (i * 37 % 30) / 10, votes: gem ? 90 : 300 + (i * 7919) % 20000, popularity: 1 + (i * 104729) % 500,
      runtime: kind === 'movie' ? [84, 97, 112, 131, 158][i % 5] : [24, 45, 52][i % 3], age: LABEL[t.key === 'haunted' || t.key === 'war' ? 3 + i % 2 : i % 4],
      // Первые шесть названий темы — одна серия фильмов на каждые три части
      collection: kind === 'movie' && n > 0 && n < 4 ? { id: 7000 + THEMES.indexOf(t) * 100 + i % t.names.length, name: `${pick(t.names, 1)}: серия` } : null,
    }
  }
  const spread = (kind, count, themes, anime) => { for (let k = 0; k < count; k++) all.push(make(kind, themes[k % themes.length], Math.floor(k / themes.length), anime)) }
  spread('movie', size, THEMES)
  spread('series', Math.floor(size / 2), THEMES)
  spread('series', 24, ANIME, true)
  spread('movie', 8, ANIME, true)
  return all
}

const brief = t => ({ id: t.id, media_type: t.kind === 'movie' ? 'movie' : 'tv', ...(t.kind === 'movie' ? { title: t.title, original_title: t.original, release_date: `${t.year}-05-01` } : { name: t.title, original_name: t.original, first_air_date: `${t.year}-05-01` }),
  overview: t.overview, poster_path: `/p${t.id}.jpg`, backdrop_path: `/b${t.id}.jpg`, vote_average: t.rating, vote_count: t.votes, popularity: t.popularity, genre_ids: t.genres, original_language: t.anime ? 'ja' : 'en', adult: false })
const full = (t, person) => ({ ...brief(t), genres: t.genres.map(id => ({ id, name: GENRES[id] ?? TV[id] })), runtime: t.runtime, episode_run_time: [t.runtime], status: 'Released', belongs_to_collection: t.collection,
  production_companies: [{ name: t.company }], production_countries: [{ name: t.country }], keywords: { keywords: t.words.map(name => ({ name })) }, seasons: [],
  release_dates: { results: [{ iso_3166_1: 'DE', release_dates: [{ certification: t.age }] }] }, content_ratings: { results: [{ iso_3166_1: 'DE', rating: t.age }] },
  credits: people(t, person), aggregate_credits: people(t, person), created_by: [], external_ids: {}, alternative_titles: {}, images: {}, videos: { results: [] } })
const people = (t, person) => ({ cast: t.cast.map(name => ({ id: person(name), name, character: 'Герой' })), crew: [{ id: person(t.by), name: t.by, job: 'Director', jobs: [{ job: 'Director' }] }] })
const media = t => ({ id: t.id - 400000, format: t.kind === 'movie' ? 'MOVIE' : 'TV', isAdult: false, title: { romaji: t.latin, english: null, native: t.original }, synonyms: [], popularity: t.votes * 20, averageScore: Math.round(t.rating * 10), genres: t.ani,
  startDate: { year: t.year, month: 4, day: 1 }, description: `A story about ${t.words.join(', ')}.`, coverImage: { extraLarge: 'https://img.invalid/c.jpg' }, bannerImage: 'https://img.invalid/b.jpg', relations: { edges: [] },
  tags: t.words.map(name => ({ name, rank: 90 })), studios: { nodes: [{ name: t.company }] }, staff: { edges: [{ role: 'Director', node: { id: t.id, name: { full: t.by } } }] }, characters: { edges: [] }, countryOfOrigin: 'JP', duration: t.runtime, status: ended(t) ? 'FINISHED' : 'RELEASING', episodes: 12, streamingEpisodes: [] })

/** Сервер на 127.0.0.1: `/tmdb`, `/anilist` и `/models`. `asked` — сколько раз и что спросили; `models` — папка с настоящими файлами модели. */
export async function serve({ list = catalog(), wait = 0, models = null, port = 0 } = {}) {
  const ids = new Map()
  const person = (name) => { if (!ids.has(name)) ids.set(name, 9000 + ids.size); return ids.get(name) }
  const words = [...new Set(list.flatMap(t => t.words))]
  list.forEach(t => [t.by, ...t.cast].forEach(person))
  const self = { list, asked: [], models: 'ok', person }
  const page = (r, found, n) => json(r, { page: n, total_pages: Math.max(1, Math.ceil(found.length / 20)), total_results: found.length, results: found.slice((n - 1) * 20, n * 20).map(brief) })
  const json = (r, v, status = 200) => setTimeout(() => r.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(v)), wait)
  function tmdb(u, r) {
    const [, , root, id, what] = u.pathname.split('/')
    const q = k => u.searchParams.get(k)
    const n = Number(q('page') ?? 1)
    const kind = root === 'movie' || id === 'movie' ? 'movie' : 'series'
    const find = () => list.find(t => t.kind === kind && t.id === Number(id))
    if (root === 'genre') return json(r, { genres: Object.entries(id === 'movie' ? GENRES : TV).map(([id, name]) => ({ id: Number(id), name })) })
    if (root === 'trending') return page(r, list.filter(t => id === 'all' || t.kind === kind).toSorted((a, b) => b.popularity - a.popularity), n)
    if (root === 'search' && id === 'keyword') return json(r, { results: words.flatMap((name, i) => name === q('query') ? [{ id: i + 1, name }] : []) })
    if (root === 'search') return page(r, list.filter(t => t.kind === kind && [t.title, t.original, t.latin].some(x => x?.toLowerCase().includes(q('query').toLowerCase()))), n)
    if (root === 'discover' || id === 'top_rated' || id === 'popular') {
      const has = (k, f) => !q(k) || (q(k).includes('|') ? q(k).split('|').some(f) : q(k).split(',').every(f))
      const [from, to] = ['gte', 'lte'].map(x => q(`${kind === 'movie' ? 'primary_release_date' : 'first_air_date'}.${x}`))
      const found = list.filter(t => t.kind === kind && has('with_genres', g => t.genres.includes(Number(g))) && has('with_crew', p => person(t.by) === Number(p)) && has('with_people', p => [t.by, ...t.cast].some(x => person(x) === Number(p)))
        && has('with_keywords', w => (w === '210024' ? t.anime : t.words.includes(words[Number(w) - 1])))
        && !(q('without_genres') ?? '').split(',').some(g => t.genres.includes(Number(g))) && (!from || `${t.year}-05-01` >= from) && (!to || `${t.year}-05-01` <= to) && t.rating >= Number(q('vote_average.gte') ?? 0) && t.runtime >= Number(q('with_runtime.gte') ?? 0) && t.runtime <= Number(q('with_runtime.lte') ?? 1e4)
        && has('with_origin_country', c => ISO[t.country] === c) && has('with_status', s => (ended(t) ? ['3', '4'] : ['0', '2']).includes(s)) && has('with_original_language', () => t.anime) && (!q('certification.lte') || Number(t.age) <= Number(q('certification.lte'))) && t.votes >= Number(q('vote_count.gte') ?? 0) && (!q('with_companies') || false))
      const by = id === 'top_rated' || q('sort_by')?.startsWith('vote_average') ? 'rating' : q('sort_by')?.includes('date') ? 'year' : 'popularity'
      return page(r, found.toSorted((a, b) => b[by] - a[by]), n)
    }
    const t = find()
    if (!t) return json(r, { status_message: 'нет такого' }, 404)
    if (what === 'recommendations' || what === 'similar') return page(r, list.filter(x => x !== t && x.kind === t.kind && x.theme === t.theme).toSorted((a, b) => b.votes - a.votes).slice(0, 40), n)
    return json(r, full(t, person))
  }
  function anilist(body, r) {
    const all = list.filter(t => t.anime)
    const v = body.variables ?? {}
    if (body.query.includes('Media(')) { const t = all.find(t => media(t).id === v.id); return json(r, { data: { Media: t ? { ...media(t), recommendations: { nodes: all.filter(x => x !== t && x.theme === t.theme).map(x => ({ mediaRecommendation: media(x) })) } } : null } }) }
    if (body.query.includes('Studio(')) return json(r, { data: { Studio: { media: { pageInfo: { hasNextPage: false }, nodes: [] } } } })
    const limit = k => Number(new RegExp(`${k}: (\\d+)`).exec(body.query)?.[1] ?? NaN)
    const over = (k, x) => !(x <= limit(`${k}_greater`)) && !(x >= limit(`${k}_lesser`))
    const found = all.filter(t => (!v.s || [t.latin, t.original, t.title].some(x => x.toLowerCase().includes(v.s.toLowerCase()))) && (!body.query.includes('format_in: [MOVIE]') || t.kind === 'movie') && (!body.query.includes('format_in: [TV, TV_SHORT, ONA]') || t.kind === 'series')
      && (!v.genre || t.ani.includes(v.genre)) && !(v.without ?? []).some(g => t.ani.includes(g)) && (!v.country || v.country === 'JP') && over('averageScore', Math.round(t.rating * 10)) && over('duration', t.runtime) && over('startDate', t.year * 10000 + 401)
      && (!body.query.includes('status: FINISHED') || ended(t)) && (!body.query.includes('status: RELEASING') || !ended(t)))
    return json(r, { data: { Page: { pageInfo: { hasNextPage: false }, media: found.slice(0, 30).map(media) } } })
  }
  /** `self.models`: ok — файлы целиком, cut — связь рвётся на середине, bad — не те байты, gone — 404. */
  function file(q, u, r) {
    const name = u.pathname.endsWith('tokenizer.json') ? 'tokenizer.json' : 'model.onnx'
    if (!models || self.models === 'gone') return r.writeHead(404).end()
    const path = join(models, name)
    const size = statSync(path).size
    if (self.models === 'bad') return r.writeHead(200, { 'content-length': size }).end(Buffer.alloc(size, 7))
    const from = Number(/^bytes=(\d+)-/.exec(q.headers.range ?? '')?.[1] ?? 0)
    r.writeHead(from ? 206 : 200, { 'content-length': size - from, ...(from && { 'content-range': `bytes ${from}-${size - 1}/${size}` }) })
    if (self.models === 'cut' && !from) { createReadStream(path, { end: Math.floor(size / 3) }).on('data', d => r.write(d)).on('end', () => setTimeout(() => r.destroy(), 100)); return }
    createReadStream(path, { start: from, highWaterMark: 1 << 20 }).pipe(r)
  }
  const s = http.createServer((q, r) => {
    const u = new URL(q.url, 'http://x')
    self.asked.push(`${q.url}${q.headers.range ? ` ${q.headers.range}` : ''}`)
    if (u.pathname.startsWith('/tmdb/')) return tmdb(u, r)
    if (u.pathname.startsWith('/models/')) return file(q, u, r)
    let body = ''
    q.on('data', d => { body += d }).on('end', () => anilist(JSON.parse(body || '{"query":""}'), r))
  }).listen(port, '127.0.0.1')
  await new Promise(r => s.once('listening', r))
  const url = `http://127.0.0.1:${s.address().port}`
  return Object.assign(self, { url, env: { DALYCINEMA_TMDB_URL: `${url}/tmdb`, DALYCINEMA_ANILIST_URL: `${url}/anilist`, DALYCINEMA_MODELS_URL: `${url}/models` }, close() { s.close(); s.closeAllConnections() } })
}
