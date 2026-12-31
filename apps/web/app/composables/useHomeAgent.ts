import type { HomeAgentState, Indexer, Plugin } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Домашний агент: настроен ли, на связи ли. Пока страница открыта, состояние обновляется само */
export function useHomeAgent() {
  const { data, error, reload } = useLoad(() => api.get<HomeAgentState>('/admin/agent'))
  const { old } = useOldServer(error)
  const visible = useDocumentVisibility()
  useIntervalFn(() => { if (visible.value === 'visible' && !(error.value instanceof ApiFailure)) reload() }, 5000)
  /** Ходит через агента, а того нет: свои ошибки сейчас ни при чём */
  const away = (x: Pick<Indexer | Plugin, 'enabled' | 'viaAgent'>) => !!x.viaAgent && x.enabled && !!data.value && !agentOnline(data.value)
  return { data, error, old, reload, away }
}
