/** Отбор во «всём кино»: живёт в адресе, как и у каталога сервера */
export function useExploreFilter() {
  const route = useRoute()
  const f = computed(() => readExplore(route.query))
  const put = (patch: Record<string, string | undefined>) => navigateTo({ query: { ...route.query, ...patch } }, { replace: true })
  const set = (patch: Partial<ExploreFilter>) => put(writeExplore({ ...f.value, ...patch }))
  const clear = () => put(Object.fromEntries([...EXPLORE_KEYS, 'shelf'].map(k => [k, undefined])))
  const sort = computed({ get: () => String(route.query.sort ?? ''), set: (v) => { put({ sort: v || undefined }) } })
  return { f, set, clear, sort }
}
export type ExploreCtl = ReturnType<typeof useExploreFilter>
