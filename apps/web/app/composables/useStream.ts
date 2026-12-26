import type { WatchSource } from 'vue'
import { ApiFailure, api } from '~/api/client'

interface Ask { path: string, query: Record<string, string | number | null | undefined> }
interface Options<T> {
  key: (x: T) => string
  /** Сервер старше сайта: обычный запрос вместо потока */
  old: (signal: AbortSignal) => Promise<{ items: T[], sources?: StreamSource[] }>
  /** Держать прежнее, пока не пришло новое: человек дописывает запрос */
  keep?: boolean
}

/** Живой поиск: результаты приходят по мере ответа источников. Закрыли или спросили другое — прежний поиск отменяется */
export function useStream<T>(ask: () => Ask | null, deps: WatchSource[], o: Options<T>) {
  const rows = shallowRef<T[]>([])
  const sources = shallowRef<StreamSource[]>([])
  const busy = ref(false)
  const error = shallowRef<unknown>(null)
  /** Как расставил бы сервер, когда ответили все */
  const order = shallowRef<string[]>([])
  const best = ref<string | null>(null)
  let ctl: AbortController | null = null
  async function reload() {
    ctl?.abort()
    const own = ctl = new AbortController()
    const a = ask()
    let stale = !!o.keep && !!a
    const clear = () => { rows.value = []; stale = false }
    if (!stale) clear()
    sources.value = []
    order.value = []
    best.value = null
    error.value = null
    busy.value = !!a
    if (!a) return
    const mine = () => own === ctl
    try {
      let ended = false
      await api.stream<T>(a.path, a.query, own.signal, (e) => {
        if (!mine()) return
        sources.value = nextSources(sources.value, e)
        if (e.event === 'items' && e.data.items.length) { if (stale) clear(); rows.value = mergeRows(rows.value, e.data.items, o.key) }
        if (e.event === 'end') { ended = true; order.value = e.data.order ?? []; best.value = e.data.best ?? null }
      })
      // Соединение оборвалось: найденное оставляем, молчавших отмечаем
      if (mine() && !ended) sources.value = nextSources(sources.value, { event: 'end', data: { total: 0 } })
    }
    catch (e) {
      if (!mine() || (e as Error).name === 'AbortError') return
      if (e instanceof ApiFailure && e.status === 404) {
        try {
          const all = await o.old(own.signal)
          if (!mine()) return
          stale = false
          rows.value = all.items
          sources.value = all.sources ?? []
        }
        catch (x) { if (!mine() || (x as Error).name === 'AbortError') return; error.value = x }
      }
      else {
        sources.value = nextSources(sources.value, { event: 'end', data: { total: 0 } })
        if (stale || !rows.value.length) error.value = e
      }
    }
    if (!mine()) return
    if (stale) clear()
    busy.value = false
  }
  watch(deps, reload)
  reload()
  onScopeDispose(() => { ctl?.abort(); ctl = null })
  return { rows, sources, busy, error, order, best, reload }
}
