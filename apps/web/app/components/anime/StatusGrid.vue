<script setup lang="ts">
import type { ExplorePage, MyPage, WatchStatus } from '~/api/types'
// Вкладка статуса: и своё, и то, чего на сервере ещё нет
const props = defineProps<{ status: WatchStatus }>()
const emit = defineEmits<{ counts: [c: MyPage['counts']] }>()
const { t } = useI18n()
const auth = useAuth()
const route = useRoute()
const set = (k: string, v: string) => navigateTo({ query: { ...route.query, [k]: v || undefined } }, { replace: true })
const kind = computed({ get: () => (route.query.kind === 'anime' ? 'anime' : ''), set: v => set('kind', v) })
const SORT = ['title', 'score', 'rating'] as const
const sort = computed({ get: () => SORT.find(s => s === route.query.sort) ?? '', set: v => set('sort', v) })
const kinds = computed(() => [{ value: '', label: t('anime.anyKind') }, ...(auth.animeOn ? [{ value: 'anime', label: t('nav.anime') }] : [])])
const sorts = computed(() => [{ value: '', label: t('anime.sort.updated') }, ...SORT.map(value => ({ value, label: t(`anime.sort.${value}`) }))])
const query = computed(() => ({ status: props.status, anime: kind.value ? true : undefined, sort: sort.value }))
const n = ref<number | null>(null)
const took = (p: ExplorePage) => { n.value = p.total ?? null; emit('counts', (p as MyPage).counts) }
</script>

<template>
  <FilterBar plain :total="n == null ? '' : $t('n.titles', n)">
    <template #lead><slot name="lead" /><Pick v-model="kind" :options="kinds" :label="$t('filter.kind')" neutral="" /></template>
    <Pick v-model="sort" class="select--quiet" :options="sorts" :label="$t('sort.label')" />
  </FilterBar>
  <CatalogGrid path="/my" :query="query" @page="took">
    <template #empty><StateBlock :title="$t('anime.listEmpty')" :text="$t(`anime.emptyText.${status}`)" /></template>
  </CatalogGrid>
</template>
