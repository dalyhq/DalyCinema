import type { Episode, EpisodePlace, MyShow, TitleCard } from '../types'

/** «Мои сериалы»: по одному на каждый случай — есть что включить, есть не всё, нет на сервере, ждём, дата неизвестна */
export function watching(section: string | null, cards: TitleCard[], episodes: (id: string) => Episode[]): MyShow[] {
  const shows = cards.filter(c => c.kind === 'series' && (section === 'anime' ? c.anime : section === 'series' ? !c.anime : true))
  const day = (n: number) => { const d = new Date(); d.setDate(d.getDate() + n); return d.toLocaleDateString('sv') }
  const place = (season: number, episode: number, date: string | null): EpisodePlace => ({ season, episode, title: null, date })
  const cases = [
    { left: 3, ready: 3, at: 0.6, absent: null, next: place(1, 6, day(6)) },
    { left: 5, ready: 2, at: 0, absent: place(1, 4, day(-9)), next: place(1, 8, day(1)) },
    { left: 1, ready: 1, at: 0, absent: null, next: null },
    { left: 2, ready: 0, at: 0, absent: place(3, 1, day(-3)), next: place(3, 3, day(4)) },
    { left: 0, ready: 0, at: 0, absent: null, next: place(2, 1, day(22)) },
    { left: 0, ready: 0, at: 0, absent: null, next: null },
  ]
  return cases.slice(0, shows.length).map(({ at, ...c }, i) => {
    const title = shows[i]!
    const e = episodes(title.id)[i + 1]
    const target = c.ready && e ? { titleId: title.id, episodeId: e.id, season: e.season, episode: e.number, episodeTitle: e.title, durationMs: e.durationMs ?? 0, positionMs: at * (e.durationMs ?? 0), state: at ? 'resume' as const : 'next' as const } : null
    return { ...c, title, target, still: target && e ? e.still : null }
  })
}
