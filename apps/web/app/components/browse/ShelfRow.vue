<script setup lang="ts">
import type { RouteLocationRaw } from 'vue-router'
// Полка: заголовок, причина, «Все», стрелки. Стрелки гаснут у краёв и пропадают, когда листать нечего
defineProps<{ title: string, /** полка плагина: чья она; null — своего значка нет */ icon?: string | null, reason?: string | null, to?: RouteLocationRaw | null, first?: boolean, block?: boolean }>()
const row = useTemplateRef<HTMLElement>('row')
const { arrivedState, measure } = useScroll(row)
const { width } = useElementSize(row)
const overflow = ref(false)
watch(width, () => { overflow.value = !!row.value && row.value.scrollWidth > row.value.clientWidth + 4; measure() })
onUpdated(() => { overflow.value = !!row.value && row.value.scrollWidth > row.value.clientWidth + 4 })
const calm = useCalm()
const go = (dir: number) => row.value?.scrollBy({ left: dir * row.value.clientWidth * 0.8, behavior: calm.value ? 'auto' : 'smooth' })
</script>

<template>
  <section class="shelf" :class="{ 'shelf--continue': first, block }" :aria-label="title">
    <div class="shelf__head">
      <div class="shelf__titles"><h2 :class="[block ? 'block__title' : 'shelf__title', { 'shelf__title--plugin': icon !== undefined }]"><PluginIcon v-if="icon !== undefined" :icon="icon" ability="shelves" :size="20" />{{ title }}</h2><p v-if="reason" class="shelf__reason">{{ reason }}</p></div>
      <slot name="head" />
      <slot name="tools" />
      <NuxtLink v-if="to" class="shelf__all" :to="to">{{ $t('act.all') }}<Ic n="ph:caret-right" /></NuxtLink>
      <div v-if="overflow" class="shelf__nav">
        <button class="icon-btn icon-btn--sm" type="button" :disabled="arrivedState.left" :aria-label="$t('act.back')" @click="go(-1)"><Ic n="ph:caret-left" /></button>
        <button class="icon-btn icon-btn--sm" type="button" :disabled="arrivedState.right" :aria-label="$t('act.forward')" @click="go(1)"><Ic n="ph:caret-right" /></button>
      </div>
    </div>
    <div ref="row" class="row scroll-x"><slot /></div>
  </section>
</template>
