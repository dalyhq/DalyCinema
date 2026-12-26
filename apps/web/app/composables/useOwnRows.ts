import type { OwnRow, Section } from '~/api/types'
import { api } from '~/api/client'

/** Свои полки с тайтлами. settled — пришли или ждать дольше не стоит: остальную страницу они не держат */
export function useOwnRows(on: 'home' | Exclude<Section, 'all'>) {
  const own = useOwnShelves()
  const { data, pending } = useLoad(() => api.get<OwnRow[]>('/shelves/rows', { on }).catch(() => []), [() => own.stamp])
  const late = ref(false)
  const timer = setTimeout(() => { late.value = true }, 1500)
  onScopeDispose(() => clearTimeout(timer))
  return { rows: computed(() => data.value ?? []), settled: computed(() => !pending.value || late.value || !!data.value) }
}
