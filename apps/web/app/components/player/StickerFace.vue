<script setup lang="ts">
import type { Sticker } from '~/api/types'
// Сам стикер: картинка, крупный эмодзи или значок звука. Ширину задаёт тот, кто его показывает
// `volume` есть — клип идёт со звуком; нет — вместо видео немая картинка
const props = defineProps<{ s: Sticker, volume?: number }>()
const film = useTemplateRef<HTMLVideoElement>('film')
onMounted(() => {
  const v = film.value
  if (!v) return
  v.volume = Math.min(1, (props.volume ?? 0) * 0.8)
  v.muted = !props.volume
  // Звук без нажатия браузер может не пустить — пусть идёт хотя бы картинка
  v.play().catch(() => { v.muted = true; v.play().catch(() => {}) })
})
watch(() => props.volume, (x) => { if (film.value) film.value.volume = Math.min(1, (x ?? 0) * 0.8) })
</script>

<template><SoundIcon v-if="s.bare" class="stick" :icon="s.soundIcon" :color="s.soundColor" /><video v-else-if="s.clipUrl && volume !== undefined" ref="film" class="stick stick--clip" :src="s.clipUrl" :poster="s.imageUrl ?? undefined" :aria-label="s.name" :style="{ aspectRatio: `${s.width} / ${s.height}` }" playsinline disablepictureinpicture disableremoteplayback /><img v-else-if="s.imageUrl" class="stick" :src="s.imageUrl" :alt="s.name" referrerpolicy="no-referrer" :style="{ aspectRatio: `${s.width} / ${s.height}` }" draggable="false"><span v-else class="stick stick--emoji"><i>{{ s.id }}</i></span></template>
