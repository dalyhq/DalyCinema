<script setup lang="ts">
import type { Brand, Section } from '~/api/types'
const props = defineProps<{ b: Brand, section?: Section }>()
const broken = ref(false)
const to = computed(() => ({ path: `/explore/${encodeURIComponent(props.b.id)}`, query: props.section && props.section !== 'all' ? { section: props.section } : {} }))
</script>

<template>
  <NuxtLink class="brand" :to="to" draggable="false">
    <img v-if="b.logoUrl && !broken" :src="imgUrl(b.logoUrl, 320)" :alt="b.name" loading="lazy" decoding="async" referrerpolicy="no-referrer" @error="broken = true">
    <span v-else>{{ b.name }}</span>
  </NuxtLink>
</template>
