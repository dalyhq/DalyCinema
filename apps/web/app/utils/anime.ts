// Аниме: расписание, сезоны и свои статусы. Чистые функции, проверяются bun test
import type { Airing, SeasonName, WatchStatus } from '~/api/types'
import { dayDate, dayKey } from './follow'

export const WATCH_STATUSES: WatchStatus[] = ['watching', 'planned', 'completed', 'paused', 'dropped']
export const SEASON_NAMES: SeasonName[] = ['winter', 'spring', 'summer', 'fall']

export interface SeasonOf { season: SeasonName, year: number }
/** Сезон, в который попадает день: зима — январь, февраль и март, как считает AniList */
export const seasonOf = (d: Date): SeasonOf => ({ season: SEASON_NAMES[Math.floor(d.getMonth() / 3)]!, year: d.getFullYear() })
export function seasonShift(s: SeasonOf, by: number): SeasonOf {
  const n = s.year * 4 + SEASON_NAMES.indexOf(s.season) + by
  return { season: SEASON_NAMES[((n % 4) + 4) % 4]!, year: Math.floor(n / 4) }
}
/** Меньше нуля — раньше */
export const seasonDiff = (a: SeasonOf, b: SeasonOf) => (a.year - b.year) * 4 + SEASON_NAMES.indexOf(a.season) - SEASON_NAMES.indexOf(b.season)

export interface AiringDay { key: string, date: Date, items: Airing[] }
/** Серии по дням недели, по часам зрителя */
export function airingDays(items: Airing[], start: Date, count = 7): AiringDay[] {
  return Array.from({ length: count }, (_, i) => {
    const key = dayKey(new Date(start.getFullYear(), start.getMonth(), start.getDate() + i))
    return { key, date: dayDate(key), items: items.filter(x => dayKey(new Date(x.airsAt)) === key) }
  })
}

/** Сколько до мига или после него: до суток — часами, дальше — днями по календарю, чтобы «завтра» было завтра */
export function timeTo(at: Date, now: Date): { n: number, unit: 'minute' | 'hour' | 'day' } {
  const min = Math.round((at.getTime() - now.getTime()) / 60_000)
  const sign = min < 0 ? -1 : 1
  if (Math.abs(min) < 60) return { n: min || sign, unit: 'minute' }
  if (Math.abs(min) < 24 * 60) return { n: Math.round(min / 60), unit: 'hour' }
  return { n: Math.round((dayDate(dayKey(at)).getTime() - dayDate(dayKey(now)).getTime()) / 86_400_000), unit: 'day' }
}
