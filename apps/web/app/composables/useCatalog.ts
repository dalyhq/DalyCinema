import type { Facets } from '~/api/types'
import { ApiFailure, api } from '~/api/client'

/** Каталог сервера: фильтры и порядок живут в адресе, варианты с числами — от сервера */
export function useCatalog(base: MaybeRefOrGetter<Record<string, string | boolean>>, start: SortKey = 'added') {
  const route = useRoute()
  /** Как в адресе */
  const asIs = computed(() => readFilters(route.query))
  /** Как в списках сервера: ссылка со страницы тайтла называет жанр словом языка сайта, а в списке он под своим именем */
  const filters = computed(() => knownFilters(asIs.value, facets.value))
  const put = (patch: Record<string, string | undefined>) => navigateTo({ query: { ...route.query, ...patch } }, { replace: true })
  const set = (patch: Partial<CatalogFilters>) => put(writeFilters(patch))
  const toggle = (k: FilterList, v: string) => { const now = filters.value[k]; return set({ [k]: now.includes(v) ? now.filter(x => x !== v) : [...now, v] }) }
  const clear = () => put(Object.fromEntries([...FILTER_KEYS, 'shelf'].map(k => [k, undefined])))
  const count = computed(() => filterCount(filters.value))
  const sort = computed({
    get: () => (SORTS as readonly string[]).includes(String(route.query.sort)) ? route.query.sort as SortKey : start,
    set: (v) => { put({ sort: v === start ? undefined : v, order: undefined, ...(v !== 'title' && { letter: undefined }) }) },
  })
  const order = computed({
    get: () => (route.query.order === 'asc' || route.query.order === 'desc' ? route.query.order : defaultOrder(sort.value)),
    set: (v) => { put({ order: v === defaultOrder(sort.value) ? undefined : v }) },
  })
  /** Сервер старше сайта: вариантов не даёт, жанр понимает только один */
  const plain = ref(false)
  const asked = computed(() => ({ ...toValue(base), ...filterQuery(asIs.value) }))
  const { data: facets } = useLoad(async (signal) => {
    if (plain.value) return null
    try { return await api.get<Facets>('/titles/facets', asked.value, signal) }
    catch (e) {
      if (!(e instanceof ApiFailure) || e.status !== 404) throw e
      plain.value = true
      const genres = await api.get<{ name: string, count: number }[]>('/genres', toValue(base), signal)
      return { genres: genres.map(g => ({ value: facetValue(g.name), ...g })), studios: [], countries: [], tags: [], ageRatings: [], resolutions: [], audioLangs: [], subLangs: [], dubs: [], years: { min: 1950, max: new Date().getFullYear() }, letters: [] } satisfies Facets
    }
  }, [() => JSON.stringify(asked.value)])
  const query = computed(() => ({ ...toValue(base), ...filterQuery(asIs.value, plain.value), sort: sort.value, order: order.value }))
  /** Отбор без раздела — то, что запоминает своя полка */
  const own = computed(() => ({ ...filterQuery(filters.value), ...(sort.value !== 'added' && { sort: sort.value }), ...(order.value !== defaultOrder(sort.value) && { order: order.value }) }))
  return { filters, set, toggle, clear, count, sort, order, facets, plain, query, own }
}
export type Catalog = ReturnType<typeof useCatalog>
