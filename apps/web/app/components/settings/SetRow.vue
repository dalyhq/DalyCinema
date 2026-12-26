<script setup lang="ts">
defineProps<{ id: string, name: string, note?: string | null }>()
</script>

<template><div :id="`set-${id}`" class="set"><span class="set__main"><span class="set__name">{{ name }}</span><span v-if="note" class="set__note">{{ note }}</span></span><slot /></div></template>
