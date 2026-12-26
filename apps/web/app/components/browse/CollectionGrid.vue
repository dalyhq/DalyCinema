<script setup lang="ts">
import type { Collection } from '~/api/types'
import { api } from '~/api/client'
const { data, error, reload } = useLoad(() => api.get<Collection[]>('/collections'))
const creating = defineModel<boolean>('creating', { required: true })
</script>

<template>
  <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="!data" class="colls"><div v-for="n in 6" :key="n" class="sk aspect-[8/3]" /></div>
  <StateBlock v-else-if="!data.length" :title="$t('coll.empty')" :text="$t('coll.emptyText')"><button type="button" class="btn btn--ghost" @click="creating = true"><Ic n="ph:plus" /><span>{{ $t('coll.new') }}</span></button></StateBlock>
  <div v-else class="colls">
    <NuxtLink v-for="c in data" :key="c.id" class="coll" :to="`/collection/${c.id}`">
      <span class="coll__art"><span v-for="n in 4" :key="n"><Art v-if="c.posters[n - 1]" :src="c.posters[n - 1]" :w="160" title="" /></span></span>
      <span class="coll__title">{{ c.title }}</span>
      <span class="coll__meta"><Dots :parts="[$t('n.titles', c.count), c.shared ? $t('coll.shared') : null]" /></span>
    </NuxtLink>
  </div>
  <CollectionForm v-model:open="creating" @saved="c => navigateTo(`/collection/${c.id}`)" />
</template>
