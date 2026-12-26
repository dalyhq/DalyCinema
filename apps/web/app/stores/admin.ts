import type { NowPlaying, Overview } from '~/api/types'
import { api } from '~/api/client'

/** Обзор на всё управление: из него числа в меню. Старый сервер его не знает — тогда просто нет чисел */
export const useAdmin = defineStore('admin', () => {
  const overview = shallowRef<Overview | null>(null)
  const error = shallowRef<unknown>(null)
  const seeking = ref(false)
  async function refresh() {
    try { overview.value = await api.get<Overview>('/admin/overview', { tz: myZone() }); error.value = null }
    catch (e) { error.value = e }
  }
  const waiting = computed(() => waitingByPage(overview.value?.attention ?? []))
  /** Остановленный просмотр исчезает сразу, не дожидаясь опроса */
  function dropPlaying(p: NowPlaying) {
    if (overview.value) overview.value = { ...overview.value, playing: overview.value.playing.filter(x => x.id !== p.id) }
  }
  return { overview, error, seeking, refresh, waiting, dropPlaying }
})
