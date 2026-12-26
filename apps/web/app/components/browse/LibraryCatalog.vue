<script setup lang="ts">
import type { Section } from '~/api/types'
import { api } from '~/api/client'
// То, что лежит на сервере: жанр и год под рукой, остальные фильтры — в панели, выбранное — метками
const props = defineProps<{ base: Record<string, string | boolean>, start?: SortKey, /** раздел: в нём отбор можно оставить полкой */ section?: Exclude<Section, 'all'> }>()
defineEmits<{ total: [n: number | null] }>()
const { t } = useI18n()
const auth = useAuth()
const picked = usePicked()
const ctl = useCatalog(() => props.base, props.start)
const { filters: f, facets, count, sort, order, plain } = ctl
const { name, options } = useFacetNames()
const { useSpan, lengthName } = useFilters()
const { span, spanName, spans } = useSpan(() => f.value, ctl.set)
const { data: libraries } = useLoad(async () => (await api.get<{ id: string, name: string }[]>('/libraries').catch(() => [])))
const total = ref<number | null>(null)
const open = ref(false)
const grid = useTemplateRef<{ reload: () => void }>('grid')

const genres = computed({ get: () => f.value.genres, set: (v) => { ctl.set({ genres: v }) } })
const sortOptions = computed(() => SORTS.filter(s => !plain.value || ['added', 'title', 'year', 'rating', 'random'].includes(s)).map(v => ({ value: v, label: t(`cat.sort.${v}`) })))

const chips = computed(() => {
  const x = f.value
  const label = (k: FilterList, v: string) => { const n = name(k, v, facetsOf(facets.value, k)); return k === 'withoutGenres' ? t('filt.except', { name: n }) : n }
  const list: FilterChip[] = FILTER_LISTS.flatMap(k => x[k].map(v => ({ key: `${k} ${v}`, label: label(k, v), what: k === 'withoutGenres' ? '' : t(`cat.f.${k}`), drop: () => ctl.toggle(k, v) })))
  const add = (on: unknown, key: string, label: string, what: string, patch: Partial<CatalogFilters>) => { if (on) list.push({ key, label, what, drop: () => ctl.set(patch) }) }
  add(x.yearFrom || x.yearTo, 'years', spanName.value, t('cat.f.years'), { yearFrom: '', yearTo: '' })
  add(x.minutesFrom || x.minutesTo, 'length', lengthName(x.minutesFrom, x.minutesTo), t('filt.length'), { minutesFrom: '', minutesTo: '' })
  add(x.dubbed, 'dubbed', t('filt.dubbed'), '', { dubbed: false })
  add(x.seen, 'seen', t(`cat.seen.${x.seen || 'all'}`), t('cat.f.seen'), { seen: '' })
  add(x.minRating, 'rating', t('cat.ratingFrom', { n: x.minRating }), t('cat.f.rating'), { minRating: '' })
  add(x.liked, 'liked', t('cat.liked'), '', { liked: false })
  add(x.hdr, 'hdr', 'HDR', '', { hdr: false })
  add(x.status, 'status', t(`cat.status.${x.status || 'any'}`), t('cat.f.status'), { status: '' })
  add(x.library, 'library', libraries.value?.find(l => l.id === x.library)?.name ?? t('cat.f.library'), t('cat.f.library'), { library: '' })
  add(x.letter, 'letter', t('cat.letter', { l: x.letter }), '', { letter: '' })
  return list
})
const letters = computed(() => (sort.value === 'title' ? letterRow(facets.value?.letters ?? []) : []))
/** Пустой список фильтров — ещё не повод говорить «медиатека пуста» */
const all = () => api.get<string[]>('/titles/ids', ctl.query.value)
onScopeDispose(picked.stop)
watch(() => JSON.stringify(ctl.query.value), picked.stop)
</script>

<template>
  <FilterBar :chips="chips" :total="total ? $t('n.titles', total) : ''" @open="open = true" @clear="ctl.clear()">
    <template #lead><slot name="lead" /></template>
    <template #quick>
      <PickMany v-if="!genres.length" v-model="genres" :options="options('genres', facets?.genres ?? [])" :label="$t('cat.f.genres')" />
      <Pick v-if="!span" v-model="span" :options="spans" :label="$t('cat.f.years')" neutral="" bare />
    </template>
    <span class="fsum__sort"><Pick v-model="sort" class="select--quiet" :options="sortOptions" :label="$t('sort.label')" /><button v-if="sort !== 'random'" type="button" class="icon-btn icon-btn--sm" :aria-label="$t(order === 'asc' ? 'cat.asc' : 'cat.desc')" :title="$t(order === 'asc' ? 'cat.asc' : 'cat.desc')" @click="order = order === 'asc' ? 'desc' : 'asc'"><Ic :n="order === 'asc' ? 'ph:arrow-up' : 'ph:arrow-down'" /></button></span>
    <SaveShelf v-if="chips.length && section && !ctl.plain.value" :section="section" source="server" :query="ctl.own.value" :chips="chips" />
    <template #end>
      <ViewPick />
      <button type="button" class="icon-btn icon-btn--sq only-desktop" :class="{ 'is-open': picked.on }" :aria-pressed="picked.on" :aria-label="$t('pick.start')" :title="$t('pick.start')" @click="picked.on ? picked.stop() : picked.start()"><Ic n="ph:check-square" /></button>
    </template>
  </FilterBar>
  <nav v-if="letters.length > 3" class="letters scroll-x" :aria-label="$t('cat.letters')">
    <button v-for="l in letters" :key="l" type="button" :aria-pressed="f.letter === l" @click="ctl.set({ letter: f.letter === l ? '' : l })">{{ l }}</button>
  </nav>
  <CatalogGrid ref="grid" :query="ctl.query.value" :view="auth.prefs.catalog.view" :size="auth.prefs.catalog.size" pickable @total="total = $event; $emit('total', $event)">
    <template #empty>
      <StateBlock v-if="count" :title="$t('filter.nothing')" :text="$t('cat.nothingText')"><button type="button" class="btn btn--ghost" @click="ctl.clear()">{{ $t('filter.reset') }}</button></StateBlock>
      <slot v-else name="empty"><EmptyLibrary /></slot>
    </template>
  </CatalogGrid>
  <FilterDrawer v-model:open="open" :ctl="ctl" :total="total" :libraries="libraries ?? []" :episodes="base.kind === 'series' || !!base.anime" />
  <PickBar v-if="picked.on" :total="total" :all="all" @changed="grid?.reload()" />
</template>
