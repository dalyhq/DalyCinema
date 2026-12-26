import { describe, expect, test } from 'bun:test'
import type { PluginSetting, AudioTrack, CalendarItem, ExploreShelf, Marker, Saga, Shelf } from '../app/api/types'
import { bytes, clock, episodeCode, imgSet, imgUrl, imgWide, parseClock, pluralRule } from '../app/utils/format'
import { bySeason, calendarDays, dayKey, moved, ranges, splitWords, weekStart } from '../app/utils/follow'
import { authMissing, emptyFilter, formToSpec, pageMissing, parseSpec, specReady, specToForm } from '../app/utils/indexer'
import { canAutoSkip, isTail, nextUpDue } from '../app/utils/markers'
import { pluginChanges, pluginForm, pluginIssues, pluginLacks, webLink } from '../app/utils/plugin'
import { mixShelves } from '../app/utils/shelves'
import { assJoiner, cueHtml, cuesAt, mergeCues, parseVtt, partFeed, partUrl, vttTime } from '../app/utils/subtitles'
import { matchAudio } from '../app/utils/tracks'

describe('format', () => {
  test('время', () => {
    expect(clock(94_000)).toBe('1:34')
    expect(clock(3_725_000)).toBe('1:02:05')
    expect(clock(-5)).toBe('0:00')
    expect(parseClock('1:34')).toBe(94_000)
    expect(parseClock('1:02:05,5')).toBe(3_725_500)
    expect(parseClock('абв')).toBeNull()
    expect(parseClock('')).toBeNull()
  })
  test('числа и формы', () => {
    expect(bytes(1_503_238_553)).toBe('1,4\u00a0ГБ')
    expect(bytes(512)).toBe('512\u00a0Б')
    expect(episodeCode(2, 7)).toBe('2×07')
    expect([1, 2, 5, 11, 21, 104].map(n => pluralRule('ru')(n, 3))).toEqual([0, 1, 2, 2, 0, 1])
    expect([1, 2, 5, 21, 22].map(n => pluralRule('pl')(n, 3))).toEqual([0, 1, 2, 2, 1])
    expect([0, 1, 2].map(n => pluralRule('en')(n, 2))).toEqual([1, 0, 1])
    expect([1, 5].map(n => pluralRule('ja')(n, 1))).toEqual([0, 0])
  })
})

describe('WebVTT', () => {
  test('реплики, положение и порядок', () => {
    const cues = parseVtt('\uFEFFWEBVTT\r\n\r\nNOTE x\r\n\r\n2\r\n00:05.000 --> 00:06.000\r\nВторая\r\n\r\n00:00:01.000 --> 00:00:02.500 line:10% align:start\r\n<i>Песня</i>\r\nстрока')
    expect(cues.map(c => c.start)).toEqual([1000, 5000])
    expect(cues[0]).toMatchObject({ html: '<i>Песня</i><br>строка', top: true, align: 'start' })
    expect(cues[1]).toMatchObject({ html: 'Вторая', top: false })
    expect(vttTime('01:00:00.250')).toBe(3_600_250)
  })
  test('разметка безопасна', () => {
    expect(cueHtml('<img src=x onerror=alert(1)>A & <b>B')).toBe('A &amp; <b>B</b>')
    expect(cueHtml('{\\an8}Текст\\Nниже &lt;b&gt;')).toBe('Текст<br>ниже &lt;b&gt;')
    expect(cueHtml('</i>x<v Мио>y</v>')).toBe('xy')
  })
  test('повторы караоке показываются один раз', () => {
    const cues = parseVtt('WEBVTT\n\n00:01.000 --> 00:03.000\nла\n\n00:02.000 --> 00:04.000\nла')
    expect(cuesAt(cues, 2500)).toHaveLength(1)
    expect(cuesAt(cues, 4000)).toHaveLength(0)
  })
})

describe('субтитры кусками', () => {
  const ass = (...rows: string[]) => ['[Script Info]', 'PlayResY: 1080', '', '[V4+ Styles]', 'Style: Речь', '', '[Events]', 'Format: Layer, Start, End, Style, Text', ...rows].join('\r\n')
  const a = 'Dialogue: 0,0:00:01.00,0:00:03.00,Речь,Первая'
  const b = 'Dialogue: 0,0:04:59.00,0:05:02.00,Речь,На стыке'
  const c = 'Dialogue: 0,0:05:03.00,0:05:04.00,Речь,Вторая'
  test('ASS: один заголовок, реплики со стыка — один раз', () => {
    const join = assJoiner()
    join(ass(a, b))
    const text = join(ass(b, c))
    expect(text.match(/\[Events\]/g)).toHaveLength(1)
    expect(text.trim().split('\n').slice(-4)).toEqual(['Format: Layer, Start, End, Style, Text', a, b, c])
  })
  test('ASS: кусок без реплик и слои с одинаковым текстом', () => {
    const join = assJoiner()
    expect(join('')).toBe('')
    expect(join(ass())).toContain('[Events]')
    const text = join(ass(a, a.replace('Dialogue: 0', 'Dialogue: 1')))
    expect(text.match(/^Dialogue:/gm)).toHaveLength(2)
  })
  test('VTT: повтор со стыка выброшен, порядок по времени', () => {
    const late = parseVtt('WEBVTT\n\n04:59.000 --> 05:02.000\nСтык\n\n05:03.000 --> 05:04.000\nДальше')
    const early = parseVtt('WEBVTT\n\n00:01.000 --> 00:02.000\nРано\n\n04:59.000 --> 05:02.000\nСтык')
    expect(mergeCues(late, early).map(x => x.html)).toEqual(['Рано', 'Стык', 'Дальше'])
  })
  test('адрес куска', () => {
    expect(partUrl('/s/1.ass', 3)).toBe('/s/1.ass?part=3')
    expect(partUrl('/s/1.ass?key=x', 0)).toBe('/s/1.ass?key=x&part=0')
  })
  test('следующий кусок — заранее, при перемотке — нужный, ошибка — повтор', async () => {
    const asked: number[] = []
    const got: string[] = []
    let broken = true
    const feed = partFeed({ partMs: 300_000, durationMs: 1_450_000, retryMs: 5, add: x => got.push(x), load: async (n) => {
      asked.push(n)
      if (n === 4 && broken) { broken = false; throw new Error('503') }
      return `кусок ${n}`
    } })
    feed.at(0)
    feed.at(250)
    await Bun.sleep(1)
    expect(asked).toEqual([0])
    feed.at(245_000)
    await Bun.sleep(1)
    expect(asked).toEqual([0, 1])
    // Конец файла: пятого куска нет
    feed.at(1_440_000)
    feed.at(1_440_250)
    await Bun.sleep(20)
    expect(asked).toEqual([0, 1, 4, 4])
    expect(got).toEqual(['кусок 0', 'кусок 1', 'кусок 4'])
    feed.stop()
    feed.at(700_000)
    expect(asked).toHaveLength(4)
  })
})

describe('отметки', () => {
  const m = (type: Marker['type'], startMs: number, endMs: number, confidence = 0.9): Marker => ({ id: type, type, startMs, endMs, confidence, verified: false, source: 'audio' })
  const skip = { recap: 'ask', opening: 'auto', ending: 'ask', credits: 'ask' } as const
  test('автопропуск — только уверенные', () => {
    expect(canAutoSkip(m('opening', 0, 1), skip)).toBe(true)
    expect(canAutoSkip(m('opening', 0, 1, 0.6), skip)).toBe(false)
    expect(canAutoSkip({ ...m('opening', 0, 1, 0.6), verified: true }, skip)).toBe(true)
    expect(canAutoSkip(m('ending', 0, 1), skip)).toBe(false)
  })
  test('следующая серия — если после титров только анонс', () => {
    const tail = [m('ending', 1_310_000, 1_400_000), m('preview', 1_400_000, 1_450_000)]
    expect(isTail(tail, 1_320_000, 1_450_000)).toBe(true)
    // Сцена после титров: звать дальше рано
    expect(isTail([m('ending', 1_200_000, 1_290_000)], 1_210_000, 1_450_000)).toBe(false)
    expect(nextUpDue([], 1_435_000, 1_450_000)).toBe(true)
    expect(nextUpDue([], 1_400_000, 1_450_000)).toBe(false)
  })
})

test('озвучка переносится на другую серию', () => {
  const a = (id: string, lang: string, studio: string | null, def = false) => ({ id, lang, studio, dubType: 'multi', default: def }) as AudioTrack
  const next = [a('1', 'ja', null, true), a('2', 'ru', 'AniLibria'), a('3', 'ru', 'Jaskier')]
  expect(matchAudio(next, a('9', 'ru', 'Jaskier'))?.id).toBe('3')
  expect(matchAudio(next, a('9', 'ru', 'Нет такой'))?.id).toBe('2')
  expect(matchAudio(next, a('9', 'de', 'X'))?.id).toBe('1')
})

describe('описание источника', () => {
  const spec = { name: 'Полка', kind: 'html' as const, url: 'https://example.org/?q={q}', config: { rows: 'tr', fields: { title: { select: 'a' }, details: { select: 'a', attr: 'href' } }, details: { link: { select: 'a.magnet', attr: 'href' } }, headers: { Referer: 'https://example.org/' }, categories: { anime: '5' } } }
  test('форма ничего не теряет и не добавляет пустого', () => {
    expect(formToSpec(specToForm(spec))).toEqual(spec)
    expect(parseSpec(JSON.stringify(spec))).toEqual(spec)
    expect(formToSpec(specToForm({ ...spec, kind: 'torznab' })).config).toBeNull()
    expect(formToSpec(specToForm({ name: '', kind: 'rss', url: 'x', config: null })).config).toEqual({ fields: {} })
  })
  test('чужой текст', () => {
    expect(parseSpec('не JSON')).toBeNull()
    expect(parseSpec('null')).toBeNull()
    expect(parseSpec('{"kind":"html","url":"https://example.org"}')).toBeNull()
  })
  test('обязательны название и ссылка или страница', () => {
    expect(specReady(spec)).toBe(true)
    expect(specReady({ ...spec, config: { fields: { title: { select: 'a' } } } })).toBe(false)
    expect(specReady({ ...spec, kind: 'rss', config: { fields: {} } })).toBe(true)
  })
})

describe('главная', () => {
  const wide = (id: string, title = id) => ({ id, title, reason: null, items: [{}], more: true }) as unknown as ExploreShelf
  const mine = (id: string, title = id, kind = 'titles') => ({ id, title, kind, items: [{}] }) as unknown as Shelf
  const ids = (rows: { kind: string, id: string }[]) => rows.map(r => (r.kind === 'explore' ? `+${r.id}` : r.id))
  const home = { shelves: [mine('continue', '', 'continue'), mine('for-you'), mine('new'), mine('list'), mine('genre-Драма', 'Драма')] }
  test('витрина впереди, библиотека вперемежку и без повторов', () => {
    const explore = { shelves: [wide('trending'), wide('for-you'), wide('movies-now'), wide('genre-18', 'Драма')], brands: [{ id: 'b', name: 'Б', logoUrl: null }] }
    expect(ids(mixShelves(explore, home))).toEqual(['continue', '+trending', 'brands', '+for-you', 'list', '+movies-now', 'new', '+genre-18'])
  })
  test('без витрины — библиотека как есть, без библиотеки — витрина', () => {
    expect(ids(mixShelves(null, home))).toEqual(['continue', 'for-you', 'new', 'list', 'genre-Драма'])
    expect(ids(mixShelves({ shelves: [wide('trending')], brands: [] }, null))).toEqual(['+trending'])
    expect(ids(mixShelves({ shelves: [wide('trending'), wide('movies-out')], brands: [], sagas: [{ id: 's' } as Saga] }, null))).toEqual(['+trending', 'sagas', '+movies-out'])
    expect(mixShelves(null, null)).toEqual([])
  })
})

describe('слежение', () => {
  test('номера серий и сезоны', () => {
    expect(ranges([7, 5, 6, 9, 6])).toBe('5–7, 9')
    expect(bySeason([{ season: 2, number: 3 }, { season: 1, number: 8 }, { season: 2, number: 4 }])).toEqual([{ season: 1, list: '8', count: 1 }, { season: 2, list: '3–4', count: 2 }])
  })
  test('неделя начинается с понедельника, и в воскресенье тоже', () => {
    expect(dayKey(weekStart(new Date(2026, 11, 22)))).toBe('2026-12-21')
    expect(dayKey(weekStart(new Date(2026, 11, 27)))).toBe('2026-12-21')
    expect(dayKey(weekStart(new Date(2026, 11, 27), 1))).toBe('2026-12-28')
  })
  test('сезон, вышедший за день, — одна строка', () => {
    const item = (date: string, number: number, state = 'upcoming') => ({ date, title: { id: 'a' }, episode: { season: 1, number }, state, followed: true }) as unknown as CalendarItem
    const days = calendarDays([item('2026-12-22', 1), item('2026-12-22', 2), item('2026-12-22', 3, 'available'), item('2027-01-30', 9)], new Date(2026, 11, 21))
    expect(days.map(d => d.entries.length)).toEqual([0, 2, 0, 0, 0, 0, 0])
    expect(days[1]!.entries[0]!.numbers).toEqual([1, 2])
  })
  test('порядок и слова', () => {
    expect(moved(['а', 'б', 'в'], 0, 2)).toEqual(['б', 'в', 'а'])
    expect(moved(['а', 'б', 'в'], 2, 0)).toEqual(['в', 'а', 'б'])
    expect(splitWords(' CAM, TS,, CAM ')).toEqual(['CAM', 'TS'])
  })
})

describe('тонкая настройка источника', () => {
  const spec = { name: 'Полка', kind: 'html' as const, url: 'https://example.org/find', config: { method: 'post' as const, body: 'q={q}&p={page}', charset: 'windows-1251', pages: { max: 3, start: 0, step: 50 }, delayMs: 1500, login: 'form.login', filter: [{ select: '.kind', regex: 'видео', not: true }], rows: 'tr', fields: { title: { select: 'a' }, link: { select: 'a', attr: 'href' } } } }
  test('туда и обратно без потерь', () => { expect(formToSpec(specToForm(spec))).toEqual(spec) })
  test('несколько страниц без {page} — не готово', () => {
    const bad = { ...spec, config: { ...spec.config, body: 'q={q}' } }
    expect([pageMissing(bad), specReady(bad), pageMissing(spec), specReady(spec)]).toEqual([true, false, false, true])
  })
  test('пустое условие не уходит на сервер', () => {
    const f = specToForm(spec)
    f.filter = [emptyFilter()]
    expect(formToSpec(f).config).not.toHaveProperty('filter')
  })
})

describe('вход на сайт источника', () => {
  const spec = { name: 'Полка', kind: 'html' as const, url: 'https://example.org/?q={q}', config: { fields: { title: { select: 'a' }, link: { select: 'a', attr: 'href' } }, auth: { url: 'https://example.org/login', fields: { 'user[login]': '{username}', 'pass': '{password}', 'remember': '1' }, check: 'a.logout' } } }
  test('туда и обратно без потерь', () => {
    expect(formToSpec(specToForm(spec))).toEqual(spec)
    expect(parseSpec(JSON.stringify(spec))).toEqual(spec)
    expect(specToForm(spec).auth).toEqual({ url: 'https://example.org/login', user: 'user[login]', pass: 'pass', extra: 'remember: 1', check: 'a.logout' })
  })
  test('логин внутри строки остаётся среди других полей', () => {
    const odd = { ...spec, config: { ...spec.config, auth: { url: 'https://example.org/login', fields: { mail: '{username}@example.org', pass: '{password}' } } } }
    expect(formToSpec(specToForm(odd))).toEqual(odd)
    expect(authMissing(odd)).toBe(false)
  })
  test('без полей не готово, без адреса входа нет вовсе, у RSS его не бывает', () => {
    const f = specToForm(spec)
    f.auth.user = ''
    expect([authMissing(formToSpec(f)), specReady(formToSpec(f))]).toEqual([true, false])
    f.auth.url = ' '
    expect(formToSpec(f).config).not.toHaveProperty('auth')
    expect(formToSpec({ ...specToForm(spec), kind: 'rss' }).config).not.toHaveProperty('auth')
  })
})

describe('настройки плагина', () => {
  const settings: PluginSetting[] = [
    { key: 'token', label: 'Ключ', kind: 'secret', required: true },
    { key: 'team', label: 'Команда', kind: 'text', default: 'Любая', required: true },
    { key: 'limit', label: 'Сколько', kind: 'number', default: 20 },
    { key: 'format', label: 'Формат', kind: 'choice', options: [{ value: 'any', label: 'Любой' }, { value: 'srt', label: 'SRT' }], default: 'any' },
    { key: 'sdh', label: 'Для глухих', kind: 'switch', default: true },
  ]
  test('форма: секрет пуст, выбор и переключатель показывают действующее', () => {
    expect(pluginForm(settings, { limit: 30 })).toEqual({ token: '', team: '', limit: '30', format: 'any', sdh: true })
    expect(pluginForm(settings, { sdh: false, format: 'srt' })).toMatchObject({ sdh: false, format: 'srt' })
  })
  test('уходит только изменённое, пустое убирает значение', () => {
    const saved = { team: 'Дубль', limit: 2.5 }
    const f = pluginForm(settings, saved)
    expect(pluginChanges(settings, saved, f)).toEqual({})
    expect(pluginChanges(settings, saved, { ...f, limit: '2,50' })).toEqual({})
    expect(pluginChanges(settings, saved, { ...f, token: ' abc ', team: '', limit: '7,5', sdh: false })).toEqual({ token: 'abc', team: '', limit: 7.5, sdh: false })
    expect(pluginChanges(settings, saved, { ...f, limit: ' ' })).toEqual({ limit: '' })
    expect(pluginChanges(settings, saved, f, ['token'])).toEqual({ token: '' })
  })
  test('обязательное: хватает значения по умолчанию или сохранённого секрета', () => {
    const f = pluginForm(settings, {})
    expect(pluginIssues(settings, f, [])).toEqual({ token: 'required' })
    expect(pluginIssues(settings, f, ['token'])).toEqual({})
    expect(pluginIssues(settings, f, ['token'], ['token'])).toEqual({ token: 'required' })
    expect(pluginIssues(settings, { ...f, token: 'x', limit: 'много' }, [])).toEqual({ limit: 'number' })
    expect([pluginLacks({ settings, values: {}, hasSecrets: [] }), pluginLacks({ settings, values: {}, hasSecrets: ['token'] })]).toEqual([true, false])
  })
  test('ссылкой становится только обычный сайт', () => {
    expect([webLink('https://example.org'), webLink('javascript:alert(1)'), webLink(null)]).toEqual(['https://example.org', null, null])
  })
})

describe('размер картинок', () => {
  const T = 'https://image.tmdb.org/t/p'
  test('не меньше места на экране', () => {
    expect(imgUrl(`${T}/w780/a.jpg`, 200)).toBe(`${T}/w342/a.jpg`)
    expect(imgUrl(`${T}/w780/a.jpg`, 400)).toBe(`${T}/w500/a.jpg`)
    expect(imgUrl(`${T}/w1280/a.jpg`, 1920)).toBe(`${T}/original/a.jpg`)
    expect(imgUrl('/api/images/x', 400)).toBe('/api/images/x?w=400&q=2')
  })
  test('чужие адреса и логотипы не трогаем', () => {
    for (const u of ['https://cdn.example/a.jpg', `${T}/w300/logo.png`, `${T}/w300/logo.svg`]) {
      expect(imgUrl(u, 800)).toBe(u)
      expect(imgSet(u, 200)).toBeUndefined()
      expect(imgWide(u)).toBeUndefined()
    }
    expect(imgSet(null, 200)).toBeUndefined()
  })
  test('варианты под плотность и ширину', () => {
    expect(imgSet(`${T}/w780/a.jpg`, 200)).toBe(`${T}/w342/a.jpg 1x, ${T}/w500/a.jpg 2x, ${T}/w780/a.jpg 3x`)
    expect(imgWide(`${T}/w1280/a.jpg`)).toBe(`${T}/w780/a.jpg 780w, ${T}/w1280/a.jpg 1280w, ${T}/original/a.jpg 1920w`)
  })
})
