<script setup lang="ts">
import type { Explore, Section } from '~/api/types'
import { api } from '~/api/client'
// Фильмы, Сериалы, Аниме: сначала всё кино раздела, рядом — только то, что на сервере
const props = defineProps<{ title: string, section: Exclude<Section, 'all'>, base: Record<string, string | boolean> }>()
const route = useRoute()
useHead({ title: () => props.title })
const { data: explore, pending } = useLoad(() => api.get<Explore>('/explore', { section: props.section }))
// Без ключа TMDB показать нечего, кроме своего
const closed = computed(() => !!explore.value && !explore.value.enabled && !explore.value.shelves.length)
const local = computed(() => closed.value || route.query.on === 'server')
const filtered = computed(() => EXPLORE_KEYS.some(k => route.query[k]))
const { rows, settled } = useOwnRows(props.section)
const own = useOwnShelves()
/** Открыта своя полка: её название — над сеткой */
const opened = computed(() => own.list.find(s => s.id === route.query.shelf)?.title)
const here = computed(() => (FILTER_KEYS.some(k => route.query[k]) ? [] : mixShelves(null, null, rows.value.filter(r => r.shelf.source === 'server'))))
// «Мои сериалы» стоят выше полок: полки ждут их, чтобы потом не прыгнуть вниз
const mine = ref(props.section !== 'series')
const { catalog } = useNav()
const auth = useAuth()

// С фильтром полки уходят: сетка остаётся на том же месте экрана
const list = useTemplateRef<HTMLElement>('list')
watch(filtered, async () => { await nextTick(); list.value?.scrollIntoView() })
</script>

<template>
  <div class="page--plain">
    <div class="page__head page__head--section">
      <h1 class="page__title only-desktop">{{ title }}</h1>
      <div class="seg only-phone -ml-2.5" role="radiogroup" :aria-label="$t('nav.catalog')">
        <button v-for="s in catalog" :key="s.to" type="button" role="radio" :aria-checked="route.path === s.to" @click="navigateTo(s.to, { replace: true })">{{ s.label }}</button>
      </div>
      <AnimeLinks v-if="section === 'anime' && auth.catalogsOn" />
      <button v-if="!closed" type="button" class="chip scope" :aria-pressed="local" @click="navigateTo({ query: local ? {} : { on: 'server' } }, { replace: true })">{{ $t('explore.onServer') }}</button>
    </div>
    <ExploreOff :off="explore?.enabled === false && auth.catalogsOn" />
    <div v-if="section === 'series' && !filtered && route.query.on !== 'server'" class="bleed"><MyShows :section="section" @ready="mine = true" /></div>
    <template v-if="local">
      <div v-if="here.length" class="bleed pb-10"><HomeShelves :shelves="here" :section="section" first /></div>
      <h2 v-if="opened" class="sect__title mb-3">{{ opened }}</h2>
      <LibraryCatalog :base="base" :section="section" />
    </template>
    <template v-else>
      <div v-if="!filtered" class="bleed">
        <TodayShelf v-if="section === 'anime' && auth.catalogsOn" />
        <HomeShelves v-if="explore && mine && settled" :shelves="mixShelves(explore, null, rows)" :section="section" first />
        <div v-else-if="pending || !mine || !settled" class="row scroll-x" aria-busy="true"><div v-for="n in 6" :key="n" class="card card--still"><div class="sk aspect-video" /></div></div>
      </div>
      <section ref="list" :aria-label="$t('explore.catalog')">
        <h2 v-if="!filtered" class="sect__title mb-3" :class="{ 'pt-12': explore?.shelves.length }">{{ $t('explore.catalog') }}</h2>
        <h2 v-else-if="opened" class="sect__title mb-3">{{ opened }}</h2>
        <ExploreCatalog id="all" :section="section" :brands="explore?.brands" />
      </section>
    </template>
  </div>
</template>
