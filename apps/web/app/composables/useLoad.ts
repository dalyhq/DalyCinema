import type { WatchSource } from 'vue'

/** Загрузка с состояниями: старые данные остаются на экране, пока едут новые */
export function useLoad<T>(fn: (signal: AbortSignal) => Promise<T>, deps?: WatchSource[]) {
  const data = shallowRef<T | null>(null)
  const error = shallowRef<unknown>(null)
  const pending = ref(true)
  let ctl: AbortController | null = null
  async function reload() {
    ctl?.abort()
    const own = ctl = new AbortController()
    pending.value = true
    try {
      const value = await fn(own.signal)
      if (own !== ctl) return
      data.value = value
      error.value = null
    }
    catch (e) {
      if (own !== ctl || (e as Error).name === 'AbortError') return
      error.value = e
    }
    pending.value = false
  }
  if (deps) watch(deps, reload)
  reload()
  onScopeDispose(() => ctl?.abort())
  return { data, error, pending, reload }
}
