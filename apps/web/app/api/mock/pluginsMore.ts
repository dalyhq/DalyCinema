// Плагины, вторая часть мока: картинки, версии, скорость, страницы и действия. Дополняет plugins.ts
import { viaAgent } from './agent'
import type { Plugin, PluginAction, PluginAvailable, PluginBlock, PluginDoor, PluginLogLine, PluginPage, PluginSetting, TitleCard } from '../types'
import { ApiFailure } from '../client'
import { plugins } from './plugins'
import { SHOT, SIGN } from './signs'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Body = any
const flags = new URLSearchParams(location.search)
const at = (min: number) => new Date(Date.now() - min * 60_000).toISOString()
const DAY = 1440
const pause = (ms: number) => new Promise(r => setTimeout(r, ms))
const infoSettings: PluginSetting[] = [
  { key: 'key', label: 'Ключ доступа', kind: 'secret', required: true, note: 'Выдают на сайте после регистрации.', group: 'Вход' },
  { key: 'langs', label: 'На каких языках брать описания', kind: 'choice', many: true, options: [{ value: 'ru', label: 'Русский' }, { value: 'uk', label: 'Українська' }, { value: 'en', label: 'English' }], default: ['ru'], group: 'Что брать' },
  { key: 'ratings', label: 'Брать оценки зрителей', kind: 'switch', default: true, group: 'Что брать' },
  { key: 'votes', label: 'Сколько нужно голосов', kind: 'number', min: 1, max: 1000, step: 1, default: 50, note: 'Оценку с меньшим числом голосов не показываем.', group: 'Что брать', when: { key: 'ratings', is: true } },
  { key: 'skip', label: 'Не искать среди', kind: 'list', note: 'Слова из названий, которые пропускаем.', group: 'Что брать' },
  { key: 'sign', label: 'Подпись под описанием', kind: 'text-long', group: 'Вид' },
]
if (plugins.length) {
  plugins.push(
    { viaAgent, key: 'kinoteka', name: 'Кинотека', version: '1.4.0', sha256: '7c'.repeat(32), id: 'pl1', description: 'Описания, постеры и оценки из каталога «Кинотека». Хорошо знает старое и документальное кино.', author: 'Архив «Плёнка»', homepage: 'https://kinoteka.example.org', provides: ['metadata', 'actions'], hosts: ['api.kinoteka.example.org', 'img.kinoteka.example.org'], settings: infoSettings, values: { langs: ['ru', 'en'], skip: ['трейлер', 'отрывок'] }, hasSecrets: ['key'], enabled: true, home: false, lastOkAt: at(3) },
    { key: 'watch-diary', name: 'Дневник кинозала', version: '0.3.0', sha256: 'a4'.repeat(32), id: 'pl2', description: 'Раз в неделю собирает итоги: что добавили и чего не хватает.', author: 'Ника', homepage: null, provides: ['pages', 'schedule'], hosts: [], settings: [], values: {}, hasSecrets: [], enabled: true, home: false, lastOkAt: at(400) },
  )
}
const more: Record<string, Partial<Plugin>> = {
  'archive': { icon: SIGN.archive, sizeBytes: 412_000, updatedAt: at(9 * DAY), license: 'Общественное достояние', links: { site: 'https://archive.org', source: 'https://code.example.org/archive' }, screenshots: [SHOT.list, SHOT.title], stats: { calls: 1204, failures: 9, avgMs: 640, lastMs: 512 }, autoUpdate: true, categories: ['indexer'], changelog: 'Ищет и по оригинальному названию.', readme: '## Как искать\n\nПлагин спрашивает [Internet Archive](https://archive.org) по русскому и **оригинальному** названию.\n\n- понимает год;\n- пропускает отрывки и трейлеры;\n- сортирует по качеству.\n\n### Только одна коллекция\n\nВпишите её имя, например `feature_films`, в настройках.' },
  'club-subs': { icon: SIGN.subs, sizeBytes: 188_000, updatedAt: at(60 * DAY), links: { site: 'https://subs.example.org', support: 'https://subs.example.org/help' }, stats: { calls: 88, failures: 3, avgMs: 1310, lastMs: 980 }, autoUpdate: false, categories: ['subtitles'], versions: [{ version: '2.0.0', installedAt: at(60 * DAY) }, { version: '1.9.4', installedAt: at(140 * DAY) }] },
  'festival-shelves': { stats: { calls: 40, failures: 12, avgMs: 4200, lastMs: 10_000 }, restingUntil: at(-38), autoUpdate: false },
  'kinoteka': { icon: SIGN.info, sizeBytes: 640_000, updatedAt: at(4 * DAY), license: 'CC BY 4.0', links: { site: 'https://kinoteka.example.org', source: 'https://code.example.org/kinoteka', support: 'https://kinoteka.example.org/help' }, screenshots: [SHOT.title, SHOT.shelves, SHOT.list], stats: { calls: 512, failures: 0, avgMs: 240, lastMs: 190 }, autoUpdate: true, access: [], categories: ['metadata'], changelog: '- добавлены оценки зрителей;\n- постеры теперь в **полном** размере;\n- исправлен поиск по году.', versions: [{ version: '1.3.2', installedAt: at(31 * DAY) }], readme: 'Описания и постеры из открытого каталога. Ключ бесплатный.' },
  'watch-diary': { icon: SIGN.diary, sizeBytes: 96_000, updatedAt: at(20 * DAY), screenshots: [SHOT.chart, SHOT.shelves], stats: { calls: 9, failures: 0, avgMs: 80, lastMs: 74 }, autoUpdate: true, access: ['titles'], hasPage: true, readme: 'Страница с итогами недели и списком того, чего не хватает.' },
}
if (flags.get('admin') !== 'old') for (const p of plugins) Object.assign(p, { needsLogin: flags.has('login') && p.key === 'archive', versions: [], hasPage: false, access: [], categories: [], ...more[p.key] })

/** Что приехало с сервером: видно без адресов и интернета */
export const builtin: Omit<PluginAvailable, 'installed'>[] = flags.get('admin') === 'old' ? [] : [
  { key: 'watch-diary', name: 'Дневник кинозала', description: 'Раз в неделю собирает итоги: что добавили и чего не хватает.', author: 'Ника', version: '0.3.0', url: 'builtin:watch-diary', sha256: 'a4'.repeat(32), catalog: 'builtin', icon: SIGN.diary, access: ['titles'], screenshots: [SHOT.chart, SHOT.shelves], sizeBytes: 96_000, updatedAt: at(20 * DAY), provides: ['pages', 'schedule'], hosts: [], categories: ['pages'], readme: 'Страница с итогами недели и списком того, чего не хватает.' },
  { key: 'open-subs', name: 'Открытые субтитры', description: 'Субтитры со свободными лицензиями: открытые лекции и фильмы Blender.', author: 'DalyCinema', version: '1.0.0', url: 'builtin:open-subs', sha256: 'b1'.repeat(32), catalog: 'builtin', icon: SIGN.subs, access: [], changelog: 'Первая версия.', sizeBytes: 74_000, updatedAt: at(12 * DAY), license: 'Лицензии авторов', links: { source: 'https://code.example.org/open-subs' }, provides: ['subtitles'], hosts: ['subs.example.org'], categories: ['subtitles'], readme: '## Откуда субтитры\n\nТолько те, которые автор разрешил брать.\n\n1. Откройте фильм.\n2. В плеере выберите «Найти субтитры».' },
]
const shopMore: Record<string, Partial<PluginAvailable>> = {
  'weekend': { icon: SIGN.weekend, categories: ['shelves'], access: ['titles'], sizeBytes: 58_000, updatedAt: at(2 * DAY), screenshots: [SHOT.shelves], changelog: 'Не советует то, что уже посмотрели.', links: { source: 'https://code.example.org/weekend' }, readme: 'Каждую пятницу собирает три фильма: короткий, длинный и тот, который давно ждёт в библиотеке.' },
  'night-school': { icon: SIGN.school, categories: ['indexer'], access: [], hosts: ['school.example.org'], provides: ['indexer'], sizeBytes: 230_000, updatedAt: at(75 * DAY), links: { site: 'https://school.example.org' } },
}
export const withIcon = (p: Omit<PluginAvailable, 'installed'>): Omit<PluginAvailable, 'installed'> => ({ ...more[p.key], ...shopMore[p.key], ...p, icon: more[p.key]?.icon ?? shopMore[p.key]?.icon ?? null, provides: p.provides ?? shopMore[p.key]?.provides ?? plugins.find(x => x.key === p.key)?.provides ?? (/субтитры/i.test(p.description) ? ['subtitles'] : /полк/i.test(p.description) ? ['shelves'] : ['indexer']), hosts: p.hosts ?? shopMore[p.key]?.hosts ?? plugins.find(x => x.key === p.key)?.hosts ?? [] })

const texts = ['Спросили «Ночной экспресс» (1958)', 'Нашлось: 2, взяли первое', 'Ответ за 212 мс', 'Картинка 2000×3000']
let tick = 0
const live = new Map<string, PluginLogLine[]>()
function log(p: Plugin, after: string | null): PluginLogLine[] {
  const own = live.get(p.id) ?? [
    { at: at(3), level: 'info', text: 'Нашлось: 2, взяли первое' },
    { at: at(3.02), level: 'info', text: 'Спросили «Ночной экспресс» (1958)' },
    { at: at(41), level: 'warn', text: 'Сайт ответил не сразу: 4,1 с' },
    { at: at(190), level: 'error', text: p.lastError ?? 'GET https://api.kinoteka.example.org/v2/find?q=%D0%BD%D0%BE%D1%87%D1%8C → HTTP 503' },
    { at: at(300), level: 'info', text: 'Плагин запущен' },
  ]
  if (after && p.enabled && tick++ % 2) own.unshift({ at: at(0), level: 'info', text: texts[(tick >> 1) % texts.length]! })
  live.set(p.id, own)
  return own.filter(l => !after || l.at > after)
}

const goal = { hours: 5 }
function page(path: string, cards: TitleCard[], q = '', at = 1): PluginPage {
  if (path === 'gaps') return { title: 'Чего не хватает', blocks: [{ kind: 'tabs', items: [{ title: 'Неделя', path: '' }, { title: 'Чего не хватает', path: 'gaps' }], current: path }, { kind: 'text', text: 'Серии, которые уже вышли, но на сервере их **нет**.' }, { kind: 'table', columns: ['Сериал', 'Сезон', 'Серии', 'Вышли'], rows: [['Ночной город', '3', '5, 6', '12 декабря'], ['Каньон', '2', '8', '19 декабря'], ['Очень длинное название сериала про архивариусов', '1', '1–12', 'весной']] }] }
  const blocks: PluginBlock[] = [
    { kind: 'tabs', items: [{ title: 'Неделя', path: '' }, { title: 'Чего не хватает', path: 'gaps' }], current: path },
    { kind: 'stats', items: [{ label: 'Добавили', value: '14', note: 'за неделю' }, { label: 'Не хватает серий', value: '6' }, { label: 'Цель на неделю', value: `${goal.hours} ч` }] },
    { kind: 'chart', title: 'Новое по дням', unit: 'шт.', points: ['пн', 'вт', 'ср', 'чт', 'пт', 'сб', 'вс'].map((label, i) => ({ label, value: [2, 0, 1, 4, 3, 4, 0][i]! })) },
    { kind: 'cards', title: 'Посмотрите в выходные', items: cards.slice(3, 8) },
    { kind: 'heading', text: 'Подробнее' },
    { kind: 'list', items: [{ title: 'Чего не хватает', note: '6 серий', path: 'gaps' }, { title: 'Итоги прошлой недели', note: 'Ничего не добавили', buttons: [{ label: 'Обновить', icon: 'refresh', path: 'rebuild' }, { label: 'Убрать', icon: 'trash', path: 'rebuild', confirm: 'Итоги прошлой недели уберём.' }] }] },
    { kind: 'progress', label: 'Цель недели', value: 3.5, max: goal.hours, note: null },
    { kind: 'search', path: '', value: q, label: 'Найти в дневнике' },
    { kind: 'pager', path: '', page: at, pages: 4, q },
    { kind: 'divider' },
    { kind: 'form', path: 'goal', submit: 'Запомнить', fields: [{ key: 'hours', label: 'Сколько часов кино в неделю', kind: 'number', min: 1, max: 40, required: true }, { key: 'share', label: 'Показывать цель всем', kind: 'switch' }] },
    { kind: 'button', label: 'Собрать заново', path: 'rebuild', confirm: 'Нынешние итоги заменим новыми.' },
  ]
  return { title: 'Дневник кинозала', blocks }
}

export const morePluginRoutes = (cards: TitleCard[]): [string, RegExp, (m: string[], q: URLSearchParams, b: Body) => unknown][] => (flags.get('admin') === 'old' ? [] : [
  ['GET', /^\/admin\/plugins\/(pl\d)\/log$/, (m, q) => log(plugins.find(p => p.id === m[1])!, q.get('after'))],
  ['POST', /^\/admin\/plugins\/(.+)\/rollback$/, async (m, _, b) => {
    await pause(500)
    const p = plugins.find(x => x.id === m[1])!
    p.versions = [{ version: p.version, installedAt: at(0) }, ...p.versions!.filter(v => v.version !== b.version)]
    return Object.assign(p, { version: b.version })
  }],
  ['PATCH', /^\/admin\/plugins\/(pl1)$/, async (m, _, b) => {
    const p = plugins.find(x => x.id === m[1])!
    // Плагин сам проверяет настройки и показывает на поле
    if (b.values?.key) { await pause(500); if (String(b.values.key).length < 8) throw new ApiFailure(400, 'setting', 'Сайт не принял ключ: он короче, чем нужно', 'key') }
    const { values, ...rest } = b
    for (const [k, v] of Object.entries<never>(values ?? {})) { if (k === 'key') continue; if (v === '') Reflect.deleteProperty(p.values, k); else p.values[k] = v }
    return Object.assign(p, rest)
  }],
  ['GET', /^\/plugins\/pages$/, (): PluginDoor[] => plugins.filter(p => p.hasPage && p.enabled).map(p => ({ pluginId: p.id, plugin: p.name, title: p.name, icon: p.icon, audience: 'everyone' }))],
  ['GET', /^\/plugins\/actions$/, (): PluginAction[] => [{ pluginId: 'pl1', plugin: 'Кинотека', pluginIcon: SIGN.info, key: 'refresh', label: 'Обновить из Кинотеки', icon: 'refresh', confirm: null }, { pluginId: 'pl1', plugin: 'Кинотека', pluginIcon: SIGN.info, key: 'forget', label: 'Отвязать от Кинотеки', icon: 'trash', confirm: 'Описание и постер возьмём у следующего поставщика.' }]],
  ['POST', /^\/plugins\/(.+)\/actions\/(.+)$/, async () => { await pause(500); return { message: 'Описание обновлено', link: null, refresh: true } }],
  ['GET', /^\/plugins\/(.+)\/page$/, async (_, q) => { await pause(300); return page(q.get('path') ?? '', cards, q.get('q') ?? '', Number(q.get('page') ?? 1)) }],
  ['POST', /^\/plugins\/(.+)\/page$/, async (_, __, b) => {
    await pause(400)
    if (b.path === 'goal') goal.hours = Number(b.form.hours)
    return { ...page('', cards), message: b.path === 'goal' ? 'Цель записали' : 'Собрали заново' }
  }],
])
