import type { DiscoverItem } from '~/api/types'
import { api } from '~/api/client'

export const discoverKey = (d: Pick<DiscoverItem, 'provider' | 'kind' | 'id'>) => `${d.provider}-${d.kind}-${d.id}`

/** Тайтл витрины: на сервере его может ещё не быть, тогда страница /open заводит его и открывает */
export function useDiscover() {
  const ui = useUi()
  const auth = useAuth()
  const { t } = useI18n()
  const { toggleList } = useTitleActions()
  const { busy, act } = useAct()
  const { tasteMenu } = useTaste()
  const { statusMenu } = useMarks()
  const { waiting, wait } = useWait()

  const idOf = (d: DiscoverItem) => d.titleId ?? ui.adopted[discoverKey(d)] ?? null
  const adopt = async (d: Pick<DiscoverItem, 'provider' | 'kind' | 'id' | 'anime'>) =>
    (ui.adopted[discoverKey(d)] = (await api.post<{ id: string }>('/discover', { provider: d.provider, id: d.id, kind: d.kind, anime: d.anime })).id)
  /** find — сразу открыть раздачи */
  function link(d: DiscoverItem, find = false) {
    const id = idOf(d)
    const query = find ? { find: '1' } : {}
    return id ? { path: `/title/${id}`, query } : { path: '/open', query: { provider: d.provider, id: d.id, kind: d.kind, anime: d.anime ? '1' : undefined, ...query } }
  }
  const card = (d: DiscoverItem) => ({ id: idOf(d) ?? '', title: d.title, inList: !!d.inList })
  const inList = (d: DiscoverItem) => ui.inList(card(d))
  const toggle = (d: DiscoverItem) => act(async () => {
    if (!idOf(d)) await adopt(d)
    await toggleList(card(d))
  })
  /** «Сообщить, когда выйдет» */
  const remind = (d: DiscoverItem) => wait(d.id, d.premiere!, async () => idOf(d) ?? await adopt(d))
  const reminding = (d: DiscoverItem) => !!d.premiere && waiting(d.id, d.premiere)
  const collect = (d: DiscoverItem) => act(async () => { ui.collecting = { id: idOf(d) ?? await adopt(d), title: d.title } })
  function menu(d: DiscoverItem, el?: Element | null) {
    const go = (find = false) => { ui.peek = d; return navigateTo(link(d, find)) }
    ui.openMenu(d.title, [
      ...(d.available ? [{ icon: 'ph:play', label: t('act.watch'), act: () => navigateTo(watchLink({ titleId: idOf(d)! })) }] : auth.canFind ? [{ icon: 'ph:magnifying-glass', label: t('title.find'), act: () => go(true) }] : []),
      { icon: inList(d) ? 'ph:check' : 'ph:plus', label: t(inList(d) ? 'act.listRemove' : 'act.listAdd'), act: () => toggle(d) },
      ...(d.premiere ? [{ icon: reminding(d) ? 'ph:bell-slash' : 'ph:bell', label: t(reminding(d) ? 'film.remindStop' : 'film.remind'), act: () => remind(d) }] : []),
      { icon: 'ph:bookmarks-simple', label: t('anime.setStatus'), act: () => statusMenu(d.title, async () => idOf(d) ?? await adopt(d), el) },
      ...tasteMenu(d),
      { icon: 'ph:folder-plus', label: t('coll.put'), act: () => collect(d) },
      { icon: 'ph:info', label: t('act.info'), act: () => go() },
    ], el)
  }
  return { idOf, adopt, link, inList, toggle, remind, reminding, menu, busy }
}
