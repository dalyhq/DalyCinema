import type { Collection, Episode, PlaylistItem, QueueFrom, TitleCard, TitleDetail } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Очередь: сервер составляет, держим сами. Живёт до закрытия вкладки и переживает обновление страницы */
export const useQueue = defineStore('queue', () => {
  const ui = useUi()
  const fmt = useFmt()
  const { t } = useI18n()
  const kept = useSessionStorage<{ title: string, items: PlaylistItem[], key: string | null, repeat: Repeat }>('dc_queue', { title: '', items: [], key: null, repeat: 'off' })
  const items = computed(() => kept.value.items)
  const title = computed(() => kept.value.title)
  const key = computed({ get: () => kept.value.key, set: (v) => { kept.value = { ...kept.value, key: v } } })
  const repeat = computed({ get: () => kept.value.repeat, set: (v) => { kept.value = { ...kept.value, repeat: v } } })
  const current = computed(() => items.value.find(i => i.key === key.value) ?? null)
  const next = computed(() => neighbour(items.value, key.value, 1, repeat.value))
  const prev = computed(() => neighbour(items.value, key.value, -1, 'off'))
  const busy = ref(false)

  const asItem = (c: Pick<TitleCard, 'id' | 'title' | 'backdrop' | 'poster' | 'runtimeMs' | 'watched'>, e?: Episode | null): PlaylistItem => ({
    key: `${c.id}:${e?.id ?? ''}`, titleId: c.id, episodeId: e?.id ?? null, name: c.title, note: e ? [`S${e.season}E${e.number}`, e.title].filter(Boolean).join(' · ') : null,
    still: e?.still ?? c.backdrop ?? c.poster, durationMs: e?.durationMs ?? c.runtimeMs, positionMs: e?.positionMs ?? 0, watched: e?.watched ?? c.watched, available: e?.available ?? true,
  })
  /** Сервер без очередей: собираем из того, что он отдаёт */
  async function own(from: QueueFrom): Promise<PlaylistItem[]> {
    let out: PlaylistItem[] = []
    if (from.titleId) {
      const d = await api.get<TitleDetail>(`/titles/${from.titleId}`)
      if (d.kind === 'movie') out = [asItem(d)]
      else for (const s of d.seasons.filter(x => (from.season == null ? x.number > 0 : x.number === from.season))) out.push(...(await api.get<Episode[]>(`/titles/${d.id}/episodes`, { season: s.number })).map(e => asItem(d, e)))
    }
    else if (from.collectionId) out = (await api.get<Collection & { items: TitleCard[] }>(`/collections/${from.collectionId}`)).items.map(c => asItem(c))
    return from.shuffle ? shuffled(out, -1) : out
  }
  async function ask(from: QueueFrom) {
    try { return await api.post<PlaylistItem[]>('/queue', { from }) }
    catch (e) { if (e instanceof ApiFailure && e.status === 404 && !from.playlistId) return await own(from); throw e }
  }
  /** Составить и сразу играть; at — с какого места списка */
  async function start(from: QueueFrom, name: string, at?: Pick<PlaylistItem, 'key' | 'titleId' | 'episodeId'>) {
    if (busy.value) return
    busy.value = true
    try {
      const list = (await ask(from)).filter(i => i.available)
      const first = (at && (list.find(i => i.key === at.key) ?? list.find(i => i.titleId === at.titleId && i.episodeId === at.episodeId))) || list[0]
      if (!first) { ui.toast(t('que.nothing')); return }
      kept.value = { title: name, items: list, key: first.key, repeat: 'off' }
      await navigateTo(queueLink(first))
    }
    catch (e) { ui.toast(fmt.error(e)) }
    finally { busy.value = false }
  }
  /** В очередь: следующим за тем, что играет, или в конец */
  async function add(from: QueueFrom, name: string, soon = false, episodeId?: string) {
    try {
      const list = (await ask(from)).filter(i => i.available && (!episodeId || i.episodeId === episodeId)).map(i => ({ ...i, key: `${i.key}~${Date.now() % 1e6}` }))
      if (!list.length) { ui.toast(t('que.nothing')); return }
      const at = soon ? items.value.findIndex(i => i.key === key.value) + 1 : items.value.length
      kept.value = { ...kept.value, items: [...items.value.slice(0, at), ...list, ...items.value.slice(at)] }
      ui.toast(t('que.added', { title: name }))
    }
    catch (e) { ui.toast(fmt.error(e)) }
  }
  const order = (keys: string[]) => { kept.value = { ...kept.value, items: keys.map(k => items.value.find(i => i.key === k)!).filter(Boolean) } }
  const shuffle = () => { kept.value = { ...kept.value, items: shuffled(items.value, items.value.findIndex(i => i.key === key.value)) } }
  const clear = () => { kept.value = { title: '', items: [], key: null, repeat: 'off' } }
  return { items, title, key, repeat, current, next, prev, busy, start, add, order, shuffle, clear }
})
