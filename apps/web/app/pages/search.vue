<script setup lang="ts">
import type { DiscoverItem, MeaningSearch, SearchResult } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const route = useRoute()
const { t } = useI18n()
useHead({ title: t('nav.search') })
const text = ref(String(route.query.q ?? ''))
const field = useTemplateRef<HTMLInputElement>('field')
onMounted(() => field.value?.focus({ preventScroll: true }))
const settled = refDebounced(text, 180)
watch(settled, v => navigateTo({ query: v.trim() ? { q: v.trim() } : {} }, { replace: true }))
const asked = computed(() => settled.value.trim())
const { data, error, pending, reload } = useLoad(async signal => (asked.value ? await api.get<SearchResult>('/search', { q: asked.value }, signal) : null), [asked])
const nothing = computed(() => data.value && !data.value.titles.length && !data.value.episodes.length && !data.value.people.length)
const { data: genres } = useLoad(() => api.get<{ name: string, count: number }[]>('/genres'))
const fmt = useFmt()
const { hidden, name } = useSpoilers()

// Вне библиотеки ищем по чужим базам: ждём, пока человек допишет, и своей ошибкой обычный поиск не трогаем
const wide = computed(() => (text.value.trim().length > 1 ? text.value.trim() : ''))
const wideAsked = refDebounced(wide, 600)
const { rows: outRows, sources, error: outError, busy: outPending, reload: outReload } = useStream<DiscoverItem>(() => (wideAsked.value ? { path: '/discover/live', query: { q: wideAsked.value } } : null), [wideAsked], {
  key: discoverKey, keep: true, old: signal => api.get<{ items: DiscoverItem[] }>('/discover', { q: wideAsked.value }, signal),
})
const outBusy = computed(() => !!wide.value && (outPending.value || wide.value !== wideAsked.value))
// По описанию: «парень застрял на Марсе». Спрашиваем отдельно и только когда обычный ответ пуст или беден — его это не держит
const canMean = ref(true)
const found = computed(() => (data.value ? data.value.titles.length + data.value.episodes.length + data.value.people.length : 0))
const meant = computed(() => (canMean.value && data.value && !pending.value && wideAsked.value === asked.value && wantsMeaning(asked.value, found.value) ? asked.value : ''))
const { data: meaning, pending: meaningPending } = useLoad(async (signal) => {
  if (!meant.value) return null
  try {
    const r = await api.get<MeaningSearch>('/search/meaning', { q: meant.value }, signal)
    if (!r.ready) canMean.value = false
    return r.ready ? { q: meant.value, items: r.items } : null
  }
  catch (e) {
    // Старый сервер такого не умеет, а отказ обычному поиску не помеха
    if ((e as Error).name === 'AbortError') throw e
    if (e instanceof ApiFailure && e.status === 404) canMean.value = false
    return null
  }
}, [meant])
const similar = computed(() => { const own = new Set(data.value?.titles.map(x => x.id)); return meaning.value?.q === asked.value ? meaning.value.items.filter(d => !d.titleId || !own.has(d.titleId)) : [] })
/** Описание словами — ответ на него важнее совпадений в чужих названиях */
const meaningFirst = computed(() => asked.value.split(/\s+/).length > 2)
/** Что уже показано выше из медиатеки, второй раз не нужно */
const outside = computed(() => { const own = new Set(data.value?.titles.map(x => x.id)); const near = new Set(similar.value.map(discoverKey)); return outRows.value.filter(d => (!d.titleId || !own.has(d.titleId)) && !near.has(discoverKey(d))) })
</script>

<template>
  <div class="page--plain search-page">
    <label class="search-page__field"><Ic n="ph:magnifying-glass" /><input ref="field" v-model="text" class="search-page__input" type="search" :placeholder="$t('search.placeholder')" :aria-label="$t('nav.search')" autocomplete="off" autocapitalize="off" spellcheck="false" enterkeyhint="search" @keydown.esc="text = ''">
      <Ic v-if="asked && pending" n="ph:circle-notch" class="spin" /><button v-else-if="text" type="button" class="icon-btn" :aria-label="$t('act.clear')" @click="text = ''; field?.focus()"><Ic n="ph:x" /></button></label>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <template v-else-if="asked">
      <StateBlock v-if="nothing && !outBusy && !outside.length && !similar.length && !(meant && meaningPending)" :title="$t('search.nothing', { q: asked })" :text="$t('search.nothingText')" />
      <template v-if="data">
        <section v-if="data.titles.length" class="sect"><h2 class="sect__title mb-3">{{ $t('search.titles') }}</h2><div class="grid-posters"><TitleTile v-for="c in data.titles" :key="c.id" :t="c" /></div></section>
        <section v-if="data.episodes.length" class="sect"><h2 class="sect__title">{{ $t('search.episodes') }}</h2>
          <div class="eps-found"><NuxtLink v-for="e in data.episodes" :key="e.episode.id" class="epf" :to="watchLink({ titleId: e.titleId, episodeId: e.episode.id })"><span class="epf__img overflow-hidden" :class="{ spoil: hidden(e.episode) }"><Spoiler v-if="hidden(e.episode)" :id="e.episode.id" /><Art :src="e.episode.still" :w="160" :title="e.titleName" class="size-full object-cover" /></span><span class="min-w-0"><span class="epf__name truncate">{{ name(e.episode) }}</span><span class="epf__sub truncate"><Dots :parts="[e.titleName, fmt.seasonEp(e.episode.season, e.episode.number)]" /></span></span></NuxtLink></div></section>
        <section v-if="data.people.length" class="sect"><h2 class="sect__title mb-3">{{ $t('search.people') }}</h2><div class="flex flex-wrap gap-6"><PersonCard v-for="p in data.people" :key="p.id" :p="p" /></div></section>
      </template>
      <section v-if="similar.length && meaningFirst" class="sect"><h2 class="sect__title mb-3">{{ $t('search.meaning') }}</h2><div class="grid-posters"><DiscoverTile v-for="(d, n) in similar" :key="discoverKey(d)" :d="d" shelf="meaning" :place="n" /></div></section>
      <section v-if="wide && (data || error) && (outBusy || outError || outside.length || sources.some(s => s.state === 'failed'))" class="sect" :aria-busy="outBusy">
        <h2 class="sect__title">{{ $t('search.outside') }}</h2>
        <SourceLine v-if="!outError" ability="metadata" :sources="sources" :busy="outBusy" :found="outside.length" @retry="outReload" />
        <p v-if="outError && !outBusy" class="field__hint">{{ $t('search.outsideError') }} <button type="button" class="btn btn--text" @click="outReload">{{ $t('act.retry') }}</button></p>
        <div v-else-if="outside.length" class="grid-posters"><DiscoverTile v-for="d in outside" :key="discoverKey(d)" :d="d" /></div>
        <div v-else-if="outBusy" class="grid-posters"><div v-for="n in 6" :key="n" class="sk aspect-[2/3]" /></div>
      </section>
      <section v-if="similar.length && !meaningFirst" class="sect"><h2 class="sect__title mb-3">{{ $t('search.meaning') }}</h2><div class="grid-posters"><DiscoverTile v-for="(d, n) in similar" :key="discoverKey(d)" :d="d" shelf="meaning" :place="n" /></div></section>
    </template>
    <template v-else>
    <NuxtLink class="line line--btn wtw__door" to="/pick"><Ic class="line__ic" n="ph:armchair" /><span class="line__main"><span class="line__name">{{ $t('wtw.title') }}</span><span class="line__meta">{{ $t('wtw.lead') }}</span></span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink>
    <section v-if="genres?.length"><h2 class="sect__title mb-3">{{ $t('search.genres') }}</h2><div class="chips"><NuxtLink v-for="g in genres" :key="g.name" class="chip" :to="`/browse?genre=${encodeURIComponent(g.name)}&sort=rating&title=${encodeURIComponent(g.name)}`">{{ g.name }}<span class="text-fg-4">{{ g.count }}</span></NuxtLink></div></section>
    </template>
  </div>
</template>
