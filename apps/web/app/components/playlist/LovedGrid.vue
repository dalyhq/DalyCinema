<script setup lang="ts">
import type { Favorites } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Любимое: тайтлы с «Нравится», отмеченные серии и люди
const fmt = useFmt()
const { hidden, name } = useSpoilers()
const old = ref(false)
const { data, error, reload } = useLoad(async () => {
  try { return await api.get<Favorites>('/favorites') }
  catch (e) { if (!(e instanceof ApiFailure) || e.status !== 404) throw e; old.value = true; return { titles: [], episodes: [], people: [] } }
})
</script>

<template>
  <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="!data" class="grid-posters"><div v-for="n in 12" :key="n" class="sk aspect-[2/3]" /></div>
  <StateBlock v-else-if="!data.titles.length && !data.episodes.length && !data.people.length" :title="$t('love.none')" :text="$t(old ? 'love.old' : 'love.noneText')"><NuxtLink class="btn btn--ghost" to="/movies">{{ $t('nav.catalog') }}</NuxtLink></StateBlock>
  <template v-else>
    <section v-if="data.titles.length" class="sect"><h2 class="sect__title mb-3">{{ $t('love.titles') }}</h2><div class="grid-posters"><TitleTile v-for="x in data.titles" :key="x.id" :t="x" /></div></section>
    <section v-if="data.episodes.length" class="sect"><h2 class="sect__title mb-3">{{ $t('title.episodes') }}</h2>
      <div class="grid-posters grid-posters--thumb">
        <div v-for="x in data.episodes" :key="x.episode.id" class="card card--still"><NuxtLink class="card__link" :to="watchLink({ titleId: x.titleId, episodeId: x.episode.id })">
          <span class="card__media" :class="{ spoil: hidden(x.episode) }"><Art :src="x.episode.still" :w="360" :title="x.titleName" /><Spoiler v-if="hidden(x.episode)" :id="x.episode.id" /><span class="eprow__play"><Ic n="ph:play-fill" /></span></span>
          <span class="card__title">{{ name(x.episode) }}</span><span class="card__sub"><Dots :parts="[x.titleName, fmt.seasonEp(x.episode.season, x.episode.number)]" /></span>
        </NuxtLink></div>
      </div></section>
    <section v-if="data.people.length" class="sect"><h2 class="sect__title mb-3">{{ $t('love.people') }}</h2><div class="flex flex-wrap gap-6"><PersonCard v-for="p in data.people" :key="p.id" :p="p" /></div></section>
  </template>
</template>
