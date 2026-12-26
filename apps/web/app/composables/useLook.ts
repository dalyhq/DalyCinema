import type { Ref, WatchSource } from 'vue'
import type { TitleRelease } from '~/api/types'
import { api } from '~/api/client'

export interface Ranking { order: string[], best: string | null }
/** Осмотр найденного: сервер заглядывает внутрь лучших раздач, строки уточняются на своих местах. Новый порядок — в `next`:
 *  когда переставить список, решает тот, кто его показывает */
export function useLook(rows: Ref<TitleRelease[]>, ask: () => { path: string, query: Record<string, string | number | null> } | null, deps: WatchSource[]) {
  const progress = ref<{ done: number, total: number } | null>(null)
  const next = shallowRef<Ranking | null>(null)
  let ctl: AbortController | null = null
  const stop = () => { ctl?.abort(); ctl = null; progress.value = null }
  async function start() {
    stop()
    next.value = null
    const a = ask()
    if (!a) return
    const own = ctl = new AbortController()
    let any = false
    try {
      await api.stream<TitleRelease>(a.path, a.query, own.signal, (e) => {
        if (own !== ctl) return
        if (e.event === 'look') progress.value = e.data
        if (e.event === 'items') { any = true; rows.value = mergeRows(rows.value, e.data.items.filter(x => rows.value.some(r => r.id === x.id)), r => r.id) }
        if (e.event === 'end' && any) next.value = { order: e.data.order ?? [], best: e.data.best ?? null }
      })
    }
    // Сервер старше или связь оборвалась: список остаётся каким был
    catch { /* осмотр — не обязанность */ }
    if (own === ctl) stop()
  }
  watch(deps, start)
  onScopeDispose(stop)
  return { progress, next, stop }
}
