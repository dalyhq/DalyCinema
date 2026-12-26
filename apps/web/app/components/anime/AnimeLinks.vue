<script setup lang="ts">
import type { DiscoverItem } from '~/api/types'
import { api } from '~/api/client'
const ui = useUi()
const { link } = useDiscover()
const { busy, act } = useAct()
const lucky = () => act(async () => {
  const d = await api.get<DiscoverItem>('/anime/random')
  ui.peek = d
  await navigateTo(link(d))
})
</script>

<template>
  <nav class="alinks scroll-x" :aria-label="$t('nav.anime')">
    <NuxtLink class="chip" to="/anime/schedule">{{ $t('anime.schedule') }}</NuxtLink>
    <NuxtLink class="chip" to="/anime/season">{{ $t('anime.seasons') }}</NuxtLink>
    <NuxtLink class="chip" :to="{ path: '/list', query: { status: 'watching', kind: 'anime' } }">{{ $t('anime.lists') }}</NuxtLink>
    <MyDubs />
    <button type="button" class="chip" :disabled="busy" @click="lucky">{{ $t('anime.random') }}</button>
  </nav>
</template>
