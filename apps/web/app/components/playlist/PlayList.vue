<script setup lang="ts">
import type { PlaylistItem } from '~/api/types'
// Строки плейлиста и очереди: ручка тянется пальцем и мышью, с клавиатуры — стрелками
const props = defineProps<{ items: PlaylistItem[], current?: string | null, /** порядок менять нельзя */ fixed?: boolean }>()
defineEmits<{ pick: [key: string] }>()
const model = defineModel<string[]>({ required: true })
const { list, said, dragged, grip } = useReorder(model, k => props.items.find(i => i.key === k)?.name ?? '')
const rows = computed(() => list.value.map(k => props.items.find(i => i.key === k)!).filter(Boolean))
const fmt = useFmt()
const { hidden } = useSpoilers()
const secret = (i: PlaylistItem) => i.key !== props.current && !!i.episodeId && hidden({ ...i, id: i.episodeId })
</script>

<template>
  <ol class="lines order plist">
    <li v-for="(i, n) in rows" :key="i.key" class="line order__row plist__row" :class="{ 'is-dragged': dragged(i.key), 'is-current': i.key === current, 'is-off': !i.available }" :style="dragged(i.key) || undefined">
      <button v-if="!fixed" type="button" class="icon-btn icon-btn--sm order__grip" :aria-label="$t('order.move', { name: i.name })" v-on="grip(i.key)"><Ic n="ph:dots-six-vertical" /></button>
      <span class="order__n"><Ic v-if="i.key === current" n="ph:play-fill" class="text-amber" /><template v-else>{{ n + 1 }}</template></span>
      <button type="button" class="plist__go" :disabled="!i.available" :aria-current="i.key === current ? 'true' : undefined" @click="$emit('pick', i.key)">
        <span class="plist__img" :class="{ spoil: secret(i) }"><Spoiler v-if="secret(i)" :id="i.episodeId!" /><Art :src="i.still" :w="130" title="" /><ProgressLine v-if="i.positionMs && i.durationMs && !i.watched" :value="i.positionMs / i.durationMs" /><Ic v-else-if="i.watched" n="ph:check-circle-fill" class="plist__done" /></span>
        <span class="line__main"><span class="line__name">{{ i.name }}</span><span class="line__meta"><Dots :parts="[secret(i) ? bareNote(i.note) : i.note, i.available ? fmt.runtime(i.durationMs) : $t('pl.off')]" /></span></span>
      </button>
      <button v-if="!fixed" type="button" class="icon-btn icon-btn--sm" :aria-label="$t('settings.remove', { name: i.name })" @click="model = list.filter(k => k !== i.key)"><Ic n="ph:x" /></button>
    </li>
  </ol>
  <p class="sr-only" aria-live="polite">{{ said }}</p>
</template>
