import type { TitleFriend } from '~/api/types'

/** Каким «нравится» выглядит оценка: то же правило, что у сервера (функция thumb) */
export const thumbOf = (n: number | null): -1 | 0 | 1 => (n == null ? 0 : n >= 8 ? 1 : n <= 4 ? -1 : 0)

/** Средняя среди друзей: только тех, кто показывает, что смотрит, — остальных сервер не присылает */
export function friendsScore(list: Pick<TitleFriend, 'name' | 'score'>[]) {
  const rated = list.filter((f): f is { name: string, score: number } => !!f.score)
  return rated.length ? { value: rated.reduce((sum, f) => sum + f.score, 0) / rated.length, rated } : null
}

/** Цифра с клавиатуры: 1…9, а ноль — десять */
export const digitScore = (key: string) => (/^[0-9]$/.test(key) ? Number(key) || 10 : null)
