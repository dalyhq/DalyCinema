<script setup lang="ts">
import type { SeasonName } from '~/api/types'
// Аниме по сезонам: от нынешнего назад сколько угодно и на один вперёд
const { t } = useI18n()
const route = useRoute()
const current = seasonOf(new Date())
const edge = seasonShift(current, 1)
const at = computed(() => {
  const s = { season: SEASON_NAMES.find(x => x === route.query.season) ?? current.season, year: /^\d{4}$/.test(String(route.query.year)) ? Number(route.query.year) : current.year }
  return seasonDiff(s, edge) > 0 || s.year < 1950 ? current : s
})
const name = computed(() => t(`anime.season.${at.value.season}`, { year: at.value.year }))
useHead({ title: () => name.value })
const format = computed(() => (['tv', 'movie', 'ova'].includes(String(route.query.format)) ? String(route.query.format) : ''))
const sort = computed(() => (['rating', 'taste'].includes(String(route.query.sort)) ? String(route.query.sort) : ''))
function go(patch: Record<string, string | number>) {
  const q = { season: at.value.season, year: at.value.year, format: format.value, sort: sort.value, ...patch }
  navigateTo({ query: Object.fromEntries(Object.entries(q).filter(([, v]) => v !== '')) }, { replace: true })
}
const move = (by: number) => go({ ...seasonShift(at.value, by) })
const jump = (s: { season: SeasonName, year: number }) => go({ ...(seasonDiff(s, edge) > 0 ? edge : s) })
const seasonPick = computed({ get: () => at.value.season, set: season => jump({ season, year: at.value.year }) })
const yearPick = computed({ get: () => String(at.value.year), set: y => jump({ season: at.value.season, year: Number(y) }) })
const formatPick = computed({ get: () => format.value, set: v => go({ format: v }) })
const sortPick = computed({ get: () => sort.value, set: v => go({ sort: v }) })
const seasons = computed(() => SEASON_NAMES.filter(season => seasonDiff({ season, year: at.value.year }, edge) <= 0).map(value => ({ value, label: t(`anime.seasonName.${value}`) })))
const years = Array.from({ length: edge.year - 1959 }, (_, i) => String(edge.year - i)).map(y => ({ value: y, label: y }))
const formats = computed(() => ['', 'tv', 'movie', 'ova'].map(value => ({ value, label: t(`anime.formats.${value || 'any'}`) })))
const sorts = computed(() => [{ value: '', label: t('sort.popular') }, { value: 'taste', label: t('dubs.taste') }, { value: 'rating', label: t('sort.rating') }])
const query = computed(() => ({ season: at.value.season, year: at.value.year, format: format.value, sort: sort.value }))
</script>

<template>
  <div class="page--plain">
    <div class="page__head">
      <h1 class="sr-only" aria-live="polite">{{ name }}</h1>
      <div class="aseason"><Pick v-model="seasonPick" class="select--title" :options="seasons" :label="$t('anime.seasonLabel')" /><Pick v-model="yearPick" class="select--title" :options="years" :label="$t('filter.year')" /></div>
      <div class="cal__nav aseason__nav"><button type="button" class="icon-btn" :aria-label="$t('anime.prevSeason')" @click="move(-1)"><Ic n="ph:caret-left" /></button><button type="button" class="icon-btn" :aria-label="$t('anime.nextSeason')" :disabled="seasonDiff(at, edge) >= 0" @click="move(1)"><Ic n="ph:caret-right" /></button><button v-if="seasonDiff(at, current)" type="button" class="btn btn--text" :aria-label="$t('anime.thisSeason')" :title="$t('anime.thisSeason')" @click="go({ ...current })"><span class="only-phone"><Ic n="ph:arrow-u-up-left" /></span><span class="only-desktop">{{ $t('anime.thisSeason') }}</span></button></div>
    </div>
    <div class="filters">
      <Pick v-model="formatPick" :options="formats" :label="$t('anime.formatLabel')" neutral="" />
      <div class="filters__end"><Pick v-model="sortPick" class="select--quiet" :options="sorts" :label="$t('sort.label')" /></div>
    </div>
    <CatalogGrid path="/anime/season" :query="query">
      <template #empty><StateBlock :title="$t('filter.nothing')" :text="$t('anime.seasonEmpty')" /></template>
    </CatalogGrid>
  </div>
</template>
