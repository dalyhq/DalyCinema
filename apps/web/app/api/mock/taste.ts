// Моки рекомендаций. `?taste=old` — сервер их ещё не знает, `new` — человек новый, `thin` — данных почти нет;
// `?meaning=off|downloading|indexing|error`, `?net=off|learning|rules` — состояния на странице управления;
// `?pick=none|down`, `?company=none` — «Что посмотреть» без ответов и без тех, с кем можно
import type { AdminTaste, DiscoverItem, Feedback, Impression, Onboarding, PickRequest, TasteProfile } from '../types'
import { ApiFailure } from '../client'

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- тело запроса в моке любое
type Route = [string, RegExp, (m: string[], q: URLSearchParams, b: any) => unknown]
interface Ctx { flags: URLSearchParams, all: () => DiscoverItem[] }
const pause = (ms: number) => new Promise(ok => setTimeout(ok, ms))
const fail = (status: number, message: string): never => { throw new ApiFailure(status, 'mock', message) }
const DAY = 86_400_000
const day = (n: number) => new Date(Date.now() - n * DAY).toISOString()

const REASONS = ['Тот же режиссёр, что у «Станции Сайто»', 'Похоже по настроению на «Северный свет»', 'Неторопливая мистика, как вы любите', 'Тоже про поезда и ночные смены', 'Вы досмотрели четыре истории с таким же неспешным рассказчиком и ни одной не бросили']

export function taste({ flags, all }: Ctx) {
  const mode = flags.get('taste')
  const said = new Map<string, Feedback['value']>()
  const keyOf = (d: DiscoverItem) => [d.titleId, `${d.provider}-${d.kind}-${d.id}`]
  const kept = (d: DiscoverItem) => !keyOf(d).some(k => k && ['less', 'hide'].includes(said.get(k) ?? ''))
  const advise = (d: DiscoverItem, i: number): DiscoverItem => ({ ...d, reason: REASONS[i % REASONS.length]!, match: i % 3 === 2 ? null : 96 - i * 4 })
  /** Новые полки витрины: у каждой свои тайтлы и причины */
  const shelves = [['mood', 'Похоже по настроению на «Станцию Сайто»', null], ['gems', 'Скрытые жемчужины', 'Мало кто видел, а оценки высокие'], ['unusual', 'Вне привычного', null], ['evening', 'На один вечер', 'Не дольше 1 ч 40 мин'], ['again', 'Давно не виделись', null]] as [string, string, string | null][]

  let met = mode !== 'new'
  const muted = new Set<string>()
  let forgotten = false
  const some = (from: number, n = 4) => { const l = all(); return Array.from({ length: Math.min(n, l.length) }, (_, i) => l[(from + i) % l.length]!) }
  const facet = (key: string, kind: TasteProfile['facets'][number]['kind'], name: string, share: number, from: number, n = 4) => ({ key, kind, name, share, examples: some(from, n), muted: muted.has(key) })
  const profile = (): TasteProfile => (forgotten || mode === 'new'
    ? { facets: [], people: [], decades: [], notes: [], signals: 0, network: 'off' }
    : {
        facets: [
          facet('genre:mystery', 'genre', 'Мистика', 0.31, 0), facet('genre:drama', 'genre', 'Драма', 0.24, 3), facet('genre:scifi', 'genre', 'Фантастика', 0.17, 5), facet('genre:thriller', 'genre', 'Триллер', 0.11, 7), facet('genre:life', 'genre', 'Повседневность', 0.08, 2, 2), facet('genre:history', 'genre', 'История', 0.05, 9, 1), facet('genre:musical', 'genre', 'Мюзикл', 0.004, 4, 1),
          facet('theme:trains', 'theme', 'Поезда и вокзалы', 0.12, 1), facet('theme:small', 'theme', 'Маленькие города, где все друг друга знают и что-то недоговаривают', 0.09, 6), facet('mood:calm', 'mood', 'Спокойное', 0.42, 8), facet('mood:tense', 'mood', 'Напряжённое', 0.2, 2),
          facet('country:jp', 'country', 'Япония', 0.44, 0), facet('country:no', 'country', 'Норвегия', 0.13, 5, 2), facet('studio:kawa', 'studio', 'Kawa Pictures', 0.16, 3, 3),
        ],
        people: [{ name: 'Харуто Иноуэ', role: 'Режиссёр', count: 5 }, { name: 'Ингрид Солхейм', role: 'Актриса', count: 3 }, { name: 'Константин Варфоломеевич Преображенский-Залесский', role: 'Композитор', count: 2 }],
        decades: [{ decade: 1980, share: 0.04 }, { decade: 1990, share: 0.11 }, { decade: 2000, share: 0.15 }, { decade: 2010, share: 0.28 }, { decade: 2020, share: 0.42 }],
        notes: ['Чаще всего досматриваете неторопливую мистику.', 'Сериалы длиннее двух сезонов обычно бросаете.'], signals: 148, network: 'on',
      })

  const model: AdminTaste['meaning'] = { state: (flags.get('meaning') ?? 'ready') as AdminTaste['meaning']['state'], progress: null, sizeBytes: 135_429_554, model: 'multilingual-e5-small', license: 'MIT', source: 'https://huggingface.co/intfloat/multilingual-e5-small', titles: 1284, total: 1284, error: null }
  if (model.state === 'off') model.titles = 0
  if (model.state === 'downloading') Object.assign(model, { progress: 0.38, titles: 0 })
  if (model.state === 'indexing') Object.assign(model, { progress: 0.63, titles: 809 })
  if (model.state === 'error') Object.assign(model, { titles: 0, error: 'не удалось скачать: huggingface.co не отвечает' })
  let turn = 0
  function install() {
    const own = ++turn
    Object.assign(model, { state: 'downloading', progress: 0, titles: 0, error: null })
    const step = () => {
      if (own !== turn) return
      model.progress = Math.min(1, model.progress! + 0.2)
      if (model.state === 'indexing') model.titles = Math.round(model.progress * model.total)
      if (model.progress === 1) { if (model.state === 'indexing') { Object.assign(model, { state: 'ready', progress: null }); return } Object.assign(model, { state: 'indexing', progress: 0 }) }
      setTimeout(step, 700)
    }
    setTimeout(step, 500)
  }
  const state = (flags.get('net') ?? 'on') as AdminTaste['network']['state']
  const version = (n: number, ago: number, rows: number, network: number, rules: number, confidence: number, note: string | null = null) => ({ version: n, trainedAt: day(ago), active: state === 'on' && n === 4, rows, network, rules, confidence, note })
  const versions = state === 'off' ? [] : [version(4, 1, 8420, 0.748, 0.712, 0.97), version(3, 8, 7310, 0.716, 0.709, 0.71, 'Разница слишком мала, остались правила'), version(2, 15, 6120, 0.688, 0.705, 0.12, 'Правила точнее'), version(1, 22, 5040, 0.641, 0.702, 0.01, 'Правила точнее')]
  const network: AdminTaste['network'] = {
    state, active: versions.find(v => v.active) ?? null, versions, rows: state === 'off' ? 1240 : 8420, needed: 5000,
    note: state === 'off' ? 'Нужны ещё просмотры хотя бы двух человек' : state === 'rules' ? 'Последняя версия угадывает не лучше правил' : null,
  }
  const quality: AdminTaste['quality'] = Array.from({ length: 8 }, (_, i) => { const shown = mode === 'thin' ? 0 : 900 + i * 210 + (i % 3) * 140; const opened = Math.round(shown * (0.041 + i * 0.006 - (i % 3) * 0.004)); return { week: day((7 - i) * 7 + 6).slice(0, 10), shown, opened, watched: Math.round(opened * 0.46), hidden: Math.max(0, 24 - i * 2) } })

  const routes: Route[] = mode === 'old'
    ? [/^\/feedback$/, /^\/impressions$/, /^\/onboarding$/, /^\/taste/, /^\/pick/, /^\/search\/meaning$/, /^\/admin\/taste/].flatMap(re => ['GET', 'PUT', 'POST', 'PATCH', 'DELETE'].map((m): Route => [m, re, () => fail(404, 'Не найдено')]))
    : [
        ['PUT', /^\/feedback$/, (_, __, b: Feedback) => {
          if (flags.get('taste') === 'down') fail(503, 'сервер занят, попробуйте ещё раз')
          const key = b.titleId ?? `${b.external!.source}-${b.external!.kind}-${b.external!.id}`
          if (b.value) said.set(key, b.value)
          else said.delete(key)
        }],
        ['POST', /^\/impressions$/, (_, __, b: Impression[]) => { console.info(`мок: показы ${b.length}`, JSON.stringify(b)) }],
        ['GET', /^\/search\/meaning$/, async (_, q) => { await pause(500); return flags.get('meaning') ? { ready: false, items: [] } : { ready: true, items: (q.get('q')!.includes('щщщ') ? [] : some(2, 7)).filter(kept).map((d, i) => ({ ...advise(d, i), match: null, reason: d.overview?.split('. ')[0] ?? null })) } }],
        ['GET', /^\/onboarding$/, (): Onboarding => ({ needed: !met, items: Array.from({ length: 3 }, (_, n) => all().map(d => ({ ...d, id: d.id + n * 1000, titleId: n ? null : d.titleId }))).flat().slice(0, 30) })],
        ['POST', /^\/onboarding$/, async () => { await pause(400); met = true; forgotten = false }],
        ['GET', /^\/taste$/, () => profile()],
        ['PATCH', /^\/taste\/facets\/(.+)$/, (m, _, b: { muted: boolean }) => { const key = decodeURIComponent(m[1]!); if (b.muted) muted.add(key); else muted.delete(key); return profile() }],
        ['DELETE', /^\/taste$/, async () => { await pause(400); forgotten = true; said.clear(); muted.clear() }],
        ['GET', /^\/pick\/people$/, () => (flags.get('company') === 'none' ? [] : [{ id: 'u3', name: 'Ника' }, { id: 'u6', name: 'Агата' }, { id: 'u9', name: 'Александра Константинопольская' }])],
        ['POST', /^\/pick$/, async (_, __, b: PickRequest) => {
          await pause(700)
          if (flags.get('pick') === 'down') fail(503, 'сервер занят, попробуйте ещё раз')
          const skip = new Set((b.skip ?? []).map(x => x.titleId ?? `${x.external!.source}-${x.external!.kind}-${x.external!.id}`))
          const list = flags.get('pick') === 'none' ? [] : all().filter(d => kept(d) && !keyOf(d).some(k => k && skip.has(k)) && (!b.available || d.available) && (!b.kind || (b.kind === 'anime' ? d.anime : d.kind === b.kind && !d.anime)))
          return { items: list.slice(0, 3).map((d, i) => ({ ...advise(d, i), reason: b.withUsers?.length ? 'Подойдёт всем' : REASONS[i]! })) }
        }],
        ['GET', /^\/admin\/taste$/, (): AdminTaste => ({ meaning: model, network, quality })],
        ['POST', /^\/admin\/taste\/model$/, () => install()],
        ['DELETE', /^\/admin\/taste\/model$/, async () => { await pause(400); turn++; Object.assign(model, { state: 'off', progress: null, titles: 0, error: null }) }],
        ['POST', /^\/admin\/taste\/train$/, () => { const was = network.state; network.state = 'learning'; setTimeout(() => { network.state = was === 'learning' ? 'on' : was }, 5000) }],
      ]
  return { routes, kept, advise, shelves }
}
