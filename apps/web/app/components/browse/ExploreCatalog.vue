<script setup lang="ts">
import type { Brand, ExploreFields, ExplorePage, Section } from '~/api/types'
import { api } from '~/api/client'
// Всё кино: каталог раздела, полка целиком или одна студия
const props = defineProps<{ id: string, section: Section, brands?: Brand[] }>()
const emit = defineEmits<{ page: [p: ExplorePage], fail: [] }>()
const { t, locale } = useI18n()
const ctl = useExploreFilter()
const { f, sort } = ctl
const { useSpan, lengthName, country } = useFilters()
// Полки, собранные под человека, и новинки сервер не фильтрует
const personal = computed(() => isPersonal(props.id) || /^movies-(out|cinema)$/.test(props.id))
// На полке одного вида выбирать вид незачем
const anyKind = computed(() => props.section === 'all' && !/^(movies|series|anime)-|^upcoming$/.test(props.id))
const open = ref(false)
const total = ref<{ n: number, exact: boolean } | null>(null)
const { data: fields } = useLoad(() => api.get<ExploreFields>('/explore/filters', { section: props.section }))
const genreOptions = computed(() => (fields.value?.genres ?? []).map(g => ({ value: g.id, label: g.name })))
const genres = computed({ get: () => f.value.genres, set: (v) => { ctl.set({ genres: v, withoutGenres: f.value.withoutGenres.filter(g => !v.includes(g)) }) } })
const { span, spanName, spans } = useSpan(() => f.value, ctl.set)
const kinds = computed(() => [{ value: '', label: t('filter.anyKind') }, { value: 'movie', label: t('nav.movies') }, { value: 'series', label: t('nav.series') }, { value: 'anime', label: t('nav.anime') }])
const kind = computed({ get: () => f.value.kind, set: (v) => { ctl.set({ kind: v }) } })
// У полки свой порядок, у каталога — сначала популярное
const sortOptions = computed(() => [{ value: '', label: t(props.id === 'all' ? 'sort.popular' : 'sort.default') }, ...(props.id === 'all' ? [] : [{ value: 'popular', label: t('sort.popular') }]), { value: 'rating', label: t('sort.rating') }, { value: 'new', label: t('sort.added') }])
const own = computed((): Record<string, string> => ({ ...exploreQuery(f.value), ...(sort.value && { sort: sort.value }) }))
const query = computed(() => (personal.value ? { section: props.section } : { section: props.section, ...own.value }))
const count = computed(() => (personal.value ? 0 : exploreCount(f.value)))

const chips = computed(() => {
  const x = f.value
  const genre = (id: string) => fields.value?.genres.find(g => g.id === id)?.name ?? ''
  const list: FilterChip[] = []
  const add = (on: unknown, key: string, label: string, what: string, patch: Partial<ExploreFilter>) => { if (on && label) list.push({ key, label, what, drop: () => ctl.set(patch) }) }
  add(x.kind, 'kind', kinds.value.find(k => k.value === x.kind)?.label ?? '', t('filter.kind'), { kind: '' })
  for (const id of x.genres) add(true, `g ${id}`, genre(id), t('cat.f.genres'), { genres: x.genres.filter(g => g !== id) })
  for (const id of x.withoutGenres) add(true, `w ${id}`, t('filt.except', { name: genre(id) }), '', { withoutGenres: x.withoutGenres.filter(g => g !== id) })
  add(x.yearFrom || x.yearTo, 'years', spanName.value, t('cat.f.years'), { yearFrom: '', yearTo: '' })
  add(x.minRating, 'rating', t('cat.ratingFrom', { n: x.minRating }), t('cat.f.rating'), { minRating: '' })
  add(x.minutesFrom || x.minutesTo, 'length', lengthName(x.minutesFrom, x.minutesTo), t('filt.length'), { minutesFrom: '', minutesTo: '' })
  add(x.country, 'country', country(x.country), t('cat.f.countries'), { country: '' })
  add(x.studio, 'studio', props.brands?.find(b => b.id === x.studio)?.name ?? '', t('cat.f.studios'), { studio: '' })
  add(x.status, 'status', t(`cat.status.${x.status === 'ended' ? 'ended' : 'continuing'}`), t('cat.f.status'), { status: '' })
  add(x.unseen, 'unseen', t('cat.seen.unplayed'), t('cat.f.seen'), { unseen: false })
  return list
})
// Точное число знает только провайдер, а мы часть убираем: большое округляем, чтобы не обещать лишнего
const found = computed(() => {
  const { n = 0, exact = false } = total.value ?? {}
  if (exact) return { chips: n ? t('n.titles', n) : '', show: n ? t('cat.showN', n) : t('cat.none') }
  const step = n > 1000 ? 100 : n > 100 ? 10 : 1
  const about = (Math.round(n / step) * step).toLocaleString(locale.value)
  return n ? { chips: t('filt.about', { n: about }), show: t('filt.showAbout', { n: about }) } : { chips: '', show: t('cat.show') }
})
function page(p: ExplorePage) { total.value = p.pages <= 1 ? { n: p.items.length, exact: true } : p.total ? { n: p.total, exact: false } : null; emit('page', p) }
</script>

<template>
  <template v-if="!personal">
    <FilterBar :chips="chips" :total="found.chips" @open="open = true" @clear="ctl.clear()">
      <template #quick>
        <Pick v-if="anyKind && !kind" v-model="kind" :options="kinds" :label="$t('filter.kind')" neutral="" />
        <PickMany v-if="!genres.length" v-model="genres" :options="genreOptions" :label="$t('cat.f.genres')" />
        <Pick v-if="!span" v-model="span" :options="spans" :label="$t('cat.f.years')" neutral="" bare />
      </template>
      <Pick v-model="sort" class="select--quiet" :options="sortOptions" :label="$t('sort.label')" />
      <SaveShelf v-if="chips.length && id === 'all' && section !== 'all'" :section="section" source="all" :query="own" :chips="chips" />
    </FilterBar>
    <ExploreDrawer v-model:open="open" :ctl="ctl" :fields="fields" :section="section" :brands="brands" :kinds="anyKind ? kinds : undefined" :count="count" :show="found.show" />
  </template>
  <CatalogGrid :explore="id" :query="query" @page="page" @fail="$emit('fail')">
    <template #empty>
      <StateBlock :title="$t('filter.nothing')" :text="count ? $t('cat.nothingText') : undefined"><button v-if="count" type="button" class="btn btn--ghost" @click="ctl.clear()">{{ $t('filter.reset') }}</button></StateBlock>
    </template>
  </CatalogGrid>
</template>
