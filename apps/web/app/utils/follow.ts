// Календарь, недостающее и профили: чистые функции, проверяются bun test
import type { CalendarItem, Episode } from '~/api/types'

/** День по часам зрителя: 2026-12-22 */
export const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
/** Понедельник недели, в которой лежит дата; shift — на сколько недель сдвинуться */
export function weekStart(d: Date, shift = 0): Date {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() - (d.getDay() + 6) % 7 + shift * 7)
}
/** Полдень: переход на летнее время не сдвинет день */
export const dayDate = (key: string) => new Date(`${key}T12:00:00`)

/** 5, 6, 7, 9 → «5–7, 9» */
export function ranges(numbers: number[]): string {
  const out: [number, number][] = []
  for (const n of [...new Set(numbers)].sort((a, b) => a - b)) {
    const last = out.at(-1)
    if (last && last[1] === n - 1) last[1] = n
    else out.push([n, n])
  }
  return out.map(([a, b]) => (a === b ? `${a}` : `${a}–${b}`)).join(', ')
}

/** Серии по сезонам: [{ season: 2, list: '5–8, 12' }] */
export function bySeason(episodes: Pick<Episode, 'season' | 'number'>[]): { season: number, list: string, count: number }[] {
  const map = new Map<number, number[]>()
  for (const e of episodes) map.set(e.season, [...map.get(e.season) ?? [], e.number])
  return [...map].sort((a, b) => a[0] - b[0]).map(([season, n]) => ({ season, list: ranges(n), count: n.length }))
}

export interface CalendarEntry extends CalendarItem { key: string, /** сезон вышел целиком — одной строкой */ numbers: number[] }
export interface CalendarDay { key: string, date: Date, entries: CalendarEntry[] }
export function calendarDays(items: CalendarItem[], start: Date, count = 7): CalendarDay[] {
  return Array.from({ length: count }, (_, i) => {
    const key = dayKey(new Date(start.getFullYear(), start.getMonth(), start.getDate() + i))
    const entries = new Map<string, CalendarEntry>()
    for (const x of items) {
      if (x.date.slice(0, 10) !== key) continue
      const k = `${x.title.id}:${x.episode?.season ?? ''}:${x.state}`
      const had = entries.get(k)
      if (had) had.numbers.push(x.episode?.number ?? 0)
      else entries.set(k, { ...x, key: k, numbers: x.episode ? [x.episode.number] : [] })
    }
    return { key, date: dayDate(key), entries: [...entries.values()] }
  })
}

/** «слово, другое слово» ↔ ['слово', 'другое слово'] */
export const splitWords = (s: string) => [...new Set(s.split(',').map(x => x.trim()).filter(Boolean))]

/** Переставить: с места from на место to */
export function moved<T>(list: T[], from: number, to: number): T[] {
  const n = [...list]
  n.splice(to, 0, ...n.splice(from, 1))
  return n
}
