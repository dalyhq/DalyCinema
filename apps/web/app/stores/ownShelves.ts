import type { OwnShelf } from '~/api/types'
import { api } from '~/api/client'

/** Свои полки человека: одни и те же в разделе, на главной и в настройках */
export const useOwnShelves = defineStore('ownShelves', () => {
  const list = shallowRef<OwnShelf[]>([])
  /** Растёт с каждой правкой: по нему полки на странице берутся заново */
  const stamp = ref(0)
  let asked: Promise<void> | null = null
  const load = () => (asked = api.get<OwnShelf[]>('/shelves').then((v) => { list.value = v }, () => { asked = null }))
  const ready = () => asked ?? load()
  async function after<T>(done: Promise<T>) { const v = await done; await load(); stamp.value++; return v }
  const create = (b: Omit<OwnShelf, 'id'>) => after(api.post<OwnShelf>('/shelves', b))
  const edit = (id: string, b: Partial<Pick<OwnShelf, 'title' | 'query' | 'home'>>) => after(api.patch<OwnShelf>(`/shelves/${id}`, b))
  const remove = (id: string) => after(api.del(`/shelves/${id}`))
  const order = (ids: string[]) => after(api.put('/shelves/order', { ids }))
  return { list, stamp, ready, create, edit, remove, order }
})
