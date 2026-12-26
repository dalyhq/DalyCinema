// Моки сезона и итогов года. `?recap=off` — рассказывать не о чем
import type { DiscoverItem, Home, Recap, RecapCard, TitleCard } from '../types'
import { ApiFailure } from '../client'

const YEAR = 2026
const TABS = [['season', 'Всё'], ['season-10751', 'Семейное'], ['season-35', 'Комедии'], ['season-10749', 'Романтика'], ['season-16', 'Мультфильмы'], ['season-27', 'Страшное']].map(([id, title]) => ({ id: id!, title: title! }))
const blank = { text: null, art: null, items: [], bars: [], facts: [], guess: null }

export function recaps(flags: URLSearchParams, cards: () => TitleCard[]) {
  let seen = false
  const off = flags.get('recap') === 'off'
  const make = (): RecapCard[] => {
    const all = cards().filter(c => c.poster && c.backdrop).slice(0, 5)
    const art = (n: number) => all[n % all.length]!.backdrop ?? null
    const items = (notes?: string[]) => all.map((c, i) => ({ titleId: c.id, title: c.title, poster: c.poster ?? null, note: notes?.[i] ?? null }))
    return [
      { ...blank, id: 'cover', look: 'cover', top: 'Итоги года', value: `Ваш ${YEAR}`, text: 'Год в кино, который вы собрали сами', art: art(0) },
      { ...blank, id: 'time', look: 'fact', top: 'Время у экрана', value: '124 ч', text: 'МКС за это время облетела Землю 80 раз', art: art(1), facts: [{ name: 'Фильмы', value: '23' }, { name: 'Серии', value: '147' }, { name: 'Дни с кино', value: '96' }] },
      { ...blank, id: 'top', look: 'fact', top: 'Главное за год', value: all[0]!.title, text: '32 ч и 41 серия. Это 26 % вашего года', art: art(0), guess: { question: 'Что вы смотрели дольше всего?', options: [all[1]!.title, all[0]!.title, all[2]!.title], answer: 1 } },
      { ...blank, id: 'five', look: 'list', top: 'Больше всего времени', value: 'Пятёрка года', items: items(['32 ч', '18 ч 20 мин', '11 ч', '9 ч 40 мин', '6 ч 5 мин']) },
      { ...blank, id: 'genre', look: 'bars', top: 'Ваш жанр', value: 'Мистика', art: art(2), bars: [['Мистика', 1, 38], ['Драма', 0.7, 27], ['Фантастика и фэнтези', 0.45, 17], ['Триллер', 0.3, 11], ['Комедия', 0.18, 7]].map(([name, share, n]) => ({ name: String(name), share: Number(share), note: `${n} %` })), guess: { question: 'Какой жанр у вас главный?', options: ['Мистика', 'Драма', 'Фантастика и фэнтези'], answer: 0 } },
      { ...blank, id: 'hours', look: 'bars', top: 'Когда вы смотрите', value: 'Сова', text: 'Ещё одна серия — и спать', art: art(3), bars: [['Утро', 0.05, 2], ['День', 0.2, 9], ['Вечер', 0.9, 42], ['Ночь', 1, 47]].map(([name, share, n]) => ({ name: String(name), share: Number(share), note: `${n} %` })) },
      { ...blank, id: 'day', look: 'list', top: 'Самый долгий день', value: '14 ноября', text: '7 ч 10 мин', items: items().slice(0, 3) },
      { ...blank, id: 'together', look: 'fact', top: 'Компания года', value: 'Лев', text: 'Вы смотрели вместе 12 дней', art: art(4) },
      { ...blank, id: 'finale', look: 'finale', top: 'Итоги года', value: `Ваш ${YEAR}`, items: items(), facts: [{ name: 'Время', value: '124 ч' }, { name: 'Досмотрено', value: '23 фильма и 147 серий' }, { name: 'Ваш жанр', value: 'Мистика' }, { name: 'Вы', value: 'Сова' }] },
    ]
  }
  return {
    invite: (): Home['recap'] => (off || seen ? null : { year: YEAR, title: `Ваш ${YEAR}`, text: 'Итоги года готовы', art: cards().find(c => c.backdrop)?.backdrop ?? null }),
    /** Полка сезона — после «Сейчас смотрят» и «Для вас» */
    shelf: (all: DiscoverItem[]) => ({ id: 'season', title: 'Новогоднее кино', reason: 'До Нового года 8 дней', icon: null, more: true, items: all.filter(d => d.kind === 'movie').slice(0, 12), tabs: TABS }),
    title: (id: string) => (TABS.some(t => t.id === id) ? 'Новогоднее кино' : null),
    routes: [
      ['GET', /^\/recap\/years$/, () => (off ? [] : [YEAR])],
      ['GET', /^\/recap\/(\d+)$/, (m: string[]): Recap => { if (off || Number(m[1]) !== YEAR) throw new ApiFailure(404, 'not_found', 'Не найдено'); return { year: YEAR, title: `Ваш ${YEAR}`, cards: make(), season: 'Новогоднее кино' } }],
      ['PUT', /^\/recap\/(\d+)\/seen$/, () => { seen = true }],
    ] as [string, RegExp, (m: string[], q: URLSearchParams) => unknown][],
  }
}
