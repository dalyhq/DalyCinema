import type { PluginDoor } from '~/api/types'
import { api } from '~/api/client'

const doors = shallowRef<PluginDoor[]>([])
let asked = false
/** Страницы плагинов, открытые всем: ссылки в меню профиля и «Ещё». Спрашиваем один раз; старый сервер их не знает */
export function usePluginPages() {
  onMounted(async () => {
    if (asked) return
    asked = true
    try { doors.value = (await api.get<PluginDoor[]>('/plugins/pages')).filter(d => d.audience === 'everyone') }
    catch { asked = false }
  })
  return doors
}
