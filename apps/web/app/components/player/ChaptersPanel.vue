<script setup lang="ts">
import type { Chapter } from '~/api/types'
const props = defineProps<{ chapters: Chapter[], current: Chapter | null }>()
defineEmits<{ pick: [ms: number] }>()
const box = useTemplateRef<HTMLElement>('box')
onMounted(() => box.value?.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' }))
const pictured = computed(() => props.chapters.some(c => c.image))
</script>

<template>
  <div ref="box" class="chaps">
    <button v-for="(c, i) in chapters" :key="c.startMs" type="button" class="chap" :aria-current="c === current ? 'true' : undefined" @click="$emit('pick', c.startMs)">
      <span v-if="pictured" class="chap__img"><Art :src="c.image" :w="160" title="" /></span>
      <span class="line__main"><span class="chap__name">{{ c.title || $t('player.chapterN', { n: i + 1 }) }}</span><span class="line__meta">{{ clock(c.startMs) }}</span></span>
    </button>
  </div>
</template>
