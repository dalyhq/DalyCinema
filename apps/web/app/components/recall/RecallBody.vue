<script setup lang="ts">
import type { Recall } from '~/api/types'
import { api } from '~/api/client'
// Где остановились и что было перед этим. О том, что дальше, — только номер серии
const props = defineProps<{ titleId: string }>()
const fmt = useFmt()
const { t } = useI18n()
const { playLabel } = useTitleActions()
const { data, error, reload } = useLoad(s => api.get<Recall>(`/titles/${props.titleId}/recall`, undefined, s))
const target = computed(() => data.value?.target)
const stopped = computed(() => target.value?.state === 'resume')
const place = computed(() => {
  const x = target.value!
  const ep = fmt.seasonEp(x.season, x.episode)
  return stopped.value ? t('recall.stopped', { n: minuteOf(x.positionMs), ep }) : t('recall.next', { ep })
})
</script>

<template>
  <ErrorBlock v-if="error" :error="error" @retry="reload" />
  <div v-else-if="!data || !target" class="grid gap-4" aria-busy="true"><div class="sk h-5 w-2/3" /><div class="sk aspect-video" /><div class="sk h-20" /></div>
  <div v-else class="recall">
    <p class="recall__place">{{ place }}</p>
    <p class="recall__when"><Dots :parts="[target.episodeTitle, target.recall && $t('recall.last', { when: fmt.ago(target.recall) })]" /></p>
    <template v-for="(e, i) in data.episodes" :key="e.id">
      <h3 v-if="i === 1" class="recall__before">{{ $t('recall.before') }}</h3>
      <article class="recall__ep" :class="{ 'is-last': !i }">
        <span class="recall__still"><Art :src="e.still" :w="i ? 240 : 640" title="" /></span>
        <div class="recall__text">
          <p class="recall__num">{{ fmt.seasonEp(e.season, e.number) }}</p>
          <h4 v-if="e.title" class="recall__title">{{ e.title }}</h4>
          <p v-if="e.overview && !i" class="recall__about">{{ e.overview }}</p>
          <Overview v-else-if="e.overview" :text="e.overview" />
          <NuxtLink v-if="!i && e.available" class="btn btn--text recall__again" :to="{ path: `/watch/${titleId}`, query: { e: e.id, t: 0 } }"><Ic n="ph:arrow-counter-clockwise" />{{ $t('recall.again') }}</NuxtLink>
        </div>
      </article>
    </template>
    <div class="recall__foot"><NuxtLink class="btn btn--play" :to="watchLink(target)"><Ic n="ph:play-fill" /><span>{{ playLabel(target) }}</span><span v-if="stopped" class="btn__note">{{ fmt.left(target) }}</span></NuxtLink></div>
  </div>
</template>
