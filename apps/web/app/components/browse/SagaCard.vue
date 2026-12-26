<script setup lang="ts">
import type { Saga } from '~/api/types'
// Сага на полке: сколько посмотрено, видно по полоске, поэтому подпись — что дальше
const props = defineProps<{ s: Saga }>()
const begun = computed(() => props.s.watched > 0 || !!props.s.next?.progress)
</script>

<template>
  <div class="card card--still">
    <NuxtLink class="card__link" :to="`/saga/${s.id}`" draggable="false">
      <span class="card__media">
        <Art :src="s.backdropUrl ?? s.posterUrl" :w="360" :title="s.name" />
        <ProgressLine v-if="begun" class="progress--card" :value="s.watched / s.total" />
      </span>
      <span class="card__title">{{ s.name }}</span>
      <span class="card__sub">{{ !begun ? $t('film.parts', s.total) : s.next ? $t('film.next', { title: s.next.item.title }) : $t('film.seenOf', { n: s.watched, total: s.total }) }}</span>
    </NuxtLink>
  </div>
</template>
