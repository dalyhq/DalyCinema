<script setup lang="ts">
// Лицо друга; точка — он сейчас в сети
defineProps<{ name: string, src?: string | null, online?: boolean }>()
</script>

<template><span class="avatar friend__face" :class="{ 'is-online': online }"><Face :name="name" :src="src" /></span></template>
