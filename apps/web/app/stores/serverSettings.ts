import type { ServerSettings } from '~/api/types'
import { api } from '~/api/client'

/** Настройки сервера одни на все страницы управления: правятся по одной */
export const useServerSettings = defineStore('serverSettings', () => {
  const data = shallowRef<ServerSettings | null>(null)
  const error = shallowRef<unknown>(null)
  async function load() {
    try { data.value = await api.get<ServerSettings>('/admin/settings'); error.value = null }
    catch (e) { error.value = e }
  }
  const patch = async (path: string, value: unknown) => { data.value = await api.patch<ServerSettings>('/admin/settings', nest(path, value)) }
  return { data, error, load, patch }
})
