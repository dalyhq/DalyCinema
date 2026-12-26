<script setup lang="ts">
import type { Playlist } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const fmt = useFmt()
const old = ref(false)
const { data, error, reload } = useLoad(async () => {
  try { return await api.get<Playlist[]>('/playlists') }
  catch (e) { if (!(e instanceof ApiFailure) || e.status !== 404) throw e; old.value = true; return [] }
})
const creating = defineModel<boolean>('creating', { required: true })
</script>

<template>
  <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="!data" class="colls"><div v-for="n in 6" :key="n" class="sk aspect-[8/3]" /></div>
  <StateBlock v-else-if="!data.length" :title="$t('pl.empty')" :text="$t(old ? 'pl.old' : 'pl.emptyText')"><button v-if="!old" type="button" class="btn btn--ghost" @click="creating = true"><Ic n="ph:plus" /><span>{{ $t('pl.new') }}</span></button></StateBlock>
  <div v-else class="colls">
    <NuxtLink v-for="p in data" :key="p.id" class="coll" :to="`/playlist/${p.id}`">
      <span class="coll__art"><span v-for="n in 4" :key="n"><Art v-if="p.posters[n - 1]" :src="p.posters[n - 1]" :w="160" title="" /></span></span>
      <span class="coll__title">{{ p.title }}</span>
      <span class="coll__meta"><Dots :parts="[$t('pl.count', { n: p.count }), fmt.runtime(p.durationMs), !p.mine ? $t('pl.theirs') : p.shared ? $t('pl.shared') : null]" /></span>
    </NuxtLink>
  </div>
  <PlaylistForm v-model:open="creating" @saved="p => navigateTo(`/playlist/${p.id}`)" />
</template>
