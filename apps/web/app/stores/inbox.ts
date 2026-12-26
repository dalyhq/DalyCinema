import type { Notice, TitleRequest } from '~/api/types'
import { api } from '~/api/client'

/** Уведомления и заявки, которые ждут решения: числа у колокольчика и в меню */
export const useInbox = defineStore('inbox', () => {
  const auth = useAuth()
  const ui = useUi()
  const fmt = useFmt()
  const pending = ref(0)
  const unread = ref(0)
  const items = shallowRef<Notice[] | null>(null)
  const error = shallowRef<unknown>(null)
  async function notices() {
    try {
      const r = await api.get<{ unread: number, items: Notice[] }>('/notifications')
      unread.value = r.unread
      items.value = r.items
      error.value = null
    }
    catch (e) { error.value = e }
  }
  async function requests() {
    if (!auth.canApprove) return
    try { pending.value = (await api.get<TitleRequest[]>('/requests', { state: 'pending' })).length }
    catch { /* число у меню необязательно */ }
  }
  const refresh = () => Promise.all([notices(), requests()])
  /** Без списка — прочитано всё. Видно сразу, а при сбое возвращается как было */
  async function read(ids?: string[]) {
    const was = { items: items.value, unread: unread.value }
    const fresh = (n: Notice) => !n.read && (!ids || ids.includes(n.id))
    const n = items.value?.filter(fresh).length ?? 0
    if (ids && !n) return
    items.value = items.value?.map(x => (fresh(x) ? { ...x, read: true } : x)) ?? null
    unread.value = ids ? Math.max(0, unread.value - n) : 0
    try { await api.post('/notifications/read', ids ? { ids } : {}) }
    catch (e) { items.value = was.items; unread.value = was.unread; ui.toast(fmt.error(e)) }
  }
  return { pending, unread, items, error, refresh, notices, read }
})
