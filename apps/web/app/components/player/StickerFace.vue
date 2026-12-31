<script setup lang="ts">
import type { Sticker } from '~/api/types'
// Сам стикер: картинка, крупный эмодзи или значок звука. Ширину задаёт тот, кто его показывает
defineProps<{ s: Sticker }>()
</script>

<template><SoundIcon v-if="s.bare" class="stick" :icon="s.soundIcon" :color="s.soundColor" /><img v-else-if="s.imageUrl" class="stick" :src="s.imageUrl" :alt="s.name" referrerpolicy="no-referrer" :style="{ aspectRatio: `${s.width} / ${s.height}` }" draggable="false"><span v-else class="stick stick--emoji"><i>{{ s.id }}</i></span></template>
