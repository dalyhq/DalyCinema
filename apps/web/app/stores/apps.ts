import type { AppsInfo } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Готовые приложения на сервере. От них зависят и сама страница, и все входы на неё: нечего ставить — нет и пункта в меню */
export const useApps = defineStore('apps', () => {
  const info = shallowRef<AppsInfo | null>(null)
  const error = shallowRef<unknown>(null)
  async function load() {
    try { info.value = await api.get<AppsInfo>('/apps'); error.value = null }
    catch (e) {
      // Сервер старше сайта: приложений он не раздаёт
      if (e instanceof ApiFailure && e.status === 404) info.value = { apps: [], appStore: null }
      else error.value = e
    }
  }
  load()
  const any = computed(() => !!info.value && (info.value.apps.length > 0 || !!info.value.appStore))
  return { info, error, load, any }
})
