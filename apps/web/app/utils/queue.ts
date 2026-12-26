import type { PlaylistItem } from '~/api/types'

export type Repeat = 'off' | 'all' | 'one'
/** Перемешать всё, кроме идущего: оно остаётся первым */
export function shuffled<T>(list: T[], keep: number, random = Math.random): T[] {
  const rest = list.filter((_, i) => i !== keep)
  for (let i = rest.length - 1; i > 0; i--) { const j = Math.floor(random() * (i + 1)); [rest[i], rest[j]] = [rest[j]!, rest[i]!] }
  return keep >= 0 && list[keep] !== undefined ? [list[keep]!, ...rest] : rest
}
/** Что после и до этого места; недоступное пропускаем */
export function neighbour(items: PlaylistItem[], key: string | null, by: 1 | -1, repeat: Repeat): PlaylistItem | null {
  const at = items.findIndex(i => i.key === key)
  if (at < 0) return null
  for (let n = 1; n <= items.length; n++) {
    const i = at + by * n
    if ((i < 0 || i >= items.length) && repeat !== 'all') return null
    const it = items[(i + items.length * n) % items.length]!
    if (it.available && it.key !== key) return it
  }
  return null
}
export const queueLink = (i: Pick<PlaylistItem, 'titleId' | 'episodeId'>) => ({ path: `/watch/${i.titleId}`, query: { ...(i.episodeId && { e: i.episodeId }), q: '1' } })
