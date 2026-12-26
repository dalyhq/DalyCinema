<script setup lang="ts">
defineProps<{ name: string, src?: string | null }>()
const broken = ref(false)
</script>

<template><img v-if="src && !broken" :src="src" alt="" class="size-[34px] rounded-full object-cover" referrerpolicy="no-referrer" @error="broken = true"><span v-else>{{ initials(name).slice(0, 1) }}</span></template>
