import type { DiscoverItem, PickRequest } from '~/api/types'
import { api } from '~/api/client'

/** «Что посмотреть»: ответы и три варианта живут, пока открыт сайт, — со страницы тайтла возвращаются к ним же */
export const useTonight = defineStore('tonight', () => {
  const auth = useAuth()
  const ask = reactive({ minutes: '', mood: 'any' as NonNullable<PickRequest['mood']>, kind: '' as NonNullable<PickRequest['kind']> | '', people: [] as string[], text: '', available: !auth.canFind })
  const items = shallowRef<DiscoverItem[] | null>(null)
  const error = shallowRef<unknown>(null)
  const busy = ref(false)
  /** Уже предложенное по этим же ответам */
  let shown: DiscoverItem[] = []
  let was = ''
  const again = ref(false)
  let run = 0
  async function find(more = false) {
    const own = ++run
    const body: PickRequest = {
      minutes: Number(ask.minutes) || undefined, mood: ask.mood === 'any' ? undefined : ask.mood, kind: ask.kind || undefined,
      withUsers: ask.people.length ? [...ask.people] : undefined, text: ask.text.trim() || undefined, available: ask.available || undefined,
    }
    const key = JSON.stringify(body)
    if (!more || key !== was) shown = []
    was = key
    busy.value = true
    error.value = null
    try {
      const r = await api.post<{ items: DiscoverItem[] }>('/pick', { ...body, skip: shown.map(d => tasteTarget(d)) })
      if (own !== run) return
      again.value = shown.length > 0
      shown = [...shown, ...r.items]
      items.value = r.items
    }
    catch (e) { if (own === run) error.value = e }
    if (own === run) busy.value = false
  }
  return { ask, items, error, busy, again, find }
})
