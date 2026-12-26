import type { PluginAction } from '~/api/types'
import type { MenuItem } from '~/stores/ui'
import { api } from '~/api/client'

/** Дела плагинов для «…» у тайтла и серии. Меню открывается сразу: пункты готовим заранее через prepare() */
export function usePluginActions(titleId: MaybeRefOrGetter<string>, episodeId?: MaybeRefOrGetter<string | undefined>, refresh?: () => unknown) {
  const { t } = useI18n()
  const ui = useUi()
  const { act } = useAct()
  const list = shallowRef<PluginAction[]>([])
  /** Действие ждёт согласия: показать <Confirm> с его словами */
  const asking = shallowRef<PluginAction | null>(null)
  async function prepare() {
    try { list.value = await api.get<PluginAction[]>('/plugins/actions', { title: toValue(titleId), episode: toValue(episodeId) }) }
    catch { list.value = [] }
  }
  /** Для меню, которое не готовили заранее: ждём недолго, медленный плагин меню не задержит */
  const soon = () => Promise.race([prepare(), new Promise(ok => setTimeout(ok, 300))])
  const run = (a: PluginAction) => act(async () => {
    asking.value = null
    const r = await api.post<{ message?: string | null, link?: string | null, refresh?: boolean } | undefined>(`/plugins/${a.pluginId}/actions/${a.key}`, { titleId: toValue(titleId), episodeId: toValue(episodeId) })
    const link = r?.link
    const own = link && /^\/(?![/\\])/.test(link) ? link : null
    ui.toast(r?.message || t('plg.actionDone', { name: a.label }), own ? { action: t('plg.open'), onAction: () => navigateTo(own) } : webLink(link) ? { action: t('plg.open'), onAction: () => window.open(link!, '_blank', 'noopener') } : {})
    if (r?.refresh) await refresh?.()
  })
  const start = (a: PluginAction) => { if (a.confirm) asking.value = a; else run(a) }
  const items = computed<MenuItem[]>(() => list.value.map(a => ({ icon: deedIcon(a.icon), plugin: a.pluginIcon ? { icon: a.pluginIcon, ability: 'actions' } : undefined, label: a.label, act: () => start(a) })))
  return { items, asking, asks: computed({ get: () => !!asking.value, set: (o: boolean) => { if (!o) asking.value = null } }), run, prepare, soon }
}
