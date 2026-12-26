// Рекомендации: о каком тайтле говорим, что показали и открыли. Чистая логика — проверяется bun test
import type { DiscoverItem, Feedback, Impression, TasteTarget, TitleCard } from '~/api/types'

export type Verdict = NonNullable<Feedback['value']>
export type Advised = DiscoverItem | TitleCard
export const isWide = (x: Advised): x is DiscoverItem => 'provider' in x

/** Свой тайтл — по id, любой другой — по номеру в чужой базе. id — если его завели только что */
export function tasteTarget(x: Advised, id?: string | null): TasteTarget {
  const own = id ?? (isWide(x) ? x.titleId : x.id)
  return own ? { titleId: own } : { external: { source: (x as DiscoverItem).provider, id: x.id as number, kind: x.kind } }
}
export const targetKey = (t: TasteTarget) => (t.titleId ? t.titleId : `${t.external!.source}-${t.external!.kind}-${t.external!.id}`)
/** Один тайтл бывает и библиотечным, и витринным: ответ помним под обоими именами */
export const tasteKeys = (x: Advised, id?: string | null) => [...new Set([targetKey(tasteTarget(x, id)), ...(isWide(x) ? [`${x.provider}-${x.kind}-${x.id}`] : [])])]

/** Полки, собранные под человека: чужие фильтры на них не действуют, а показы важны для качества */
const PERSONAL = ['for-you', 'because', 'mood', 'gems', 'unusual', 'evening', 'again', 'series-whole']
export const isPersonal = (shelf: string) => PERSONAL.some(p => shelf === p || shelf.startsWith(`${p}-`) || shelf.startsWith(`${p}:`))

interface QueueOptions { every?: number, max?: number, /** столько не повторяем показ того же на той же полке */ quiet?: number }
/** Показы копятся и уходят пачкой: одна отправка раз в несколько секунд, повторный показ того же не считается */
export function impressionQueue(send: (batch: Impression[]) => Promise<unknown>, { every = 5000, max = 100, quiet = 3_600_000 }: QueueOptions = {}) {
  let waiting: Impression[] = []
  let timer: ReturnType<typeof setTimeout> | undefined
  let off = false
  const seen = new Map<string, number>()
  async function flush() {
    timer = undefined
    const batch = waiting.splice(0, max)
    if (!batch.length || off) return
    if (waiting.length) timer = setTimeout(flush, every)
    // Потерянная пачка не стоит повтора: показы нужны для статистики
    try { await send(batch) }
    catch (e) { if ([404, 405].includes((e as { status?: number }).status ?? 0)) { off = true; waiting = [] } }
  }
  function add(i: Impression) {
    if (off) return
    if (i.event === 'shown') {
      const key = `${i.shelf} ${targetKey(i)}`
      const now = Date.now()
      if (now - (seen.get(key) ?? -Infinity) < quiet) return
      seen.set(key, now)
    }
    waiting.push(i)
    timer ??= setTimeout(flush, every)
  }
  /** Человек уходит: что накопилось — сразу */
  function leave(beacon: (batch: Impression[]) => void) {
    clearTimeout(timer)
    timer = undefined
    while (waiting.length && !off) beacon(waiting.splice(0, max))
  }
  return { add, leave }
}

/** Бедный ответ обычного поиска: пусто — или находок мало, а человек явно описывает словами */
export function wantsMeaning(q: string, found: number): boolean {
  const words = q.trim().split(/\s+/).filter(Boolean)
  return q.trim().length > 2 && (found === 0 || (found < 3 && words.length > 2))
}
