<script setup lang="ts">
import type { Sticker } from '~/api/types'
// Сам стикер: картинка или крупный эмодзи. Ширину задаёт тот, кто его показывает
defineProps<{ s: Sticker }>()
</script>

<template><img v-if="s.imageUrl" class="stick" :src="s.imageUrl" :alt="s.name" referrerpolicy="no-referrer" :style="{ aspectRatio: `${s.width} / ${s.height}` }" draggable="false"><span v-else class="stick stick--emoji"><i>{{ s.id }}</i></span></template>
