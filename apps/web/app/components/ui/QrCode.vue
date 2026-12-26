<script setup lang="ts">
const props = defineProps<{ text: string, label: string }>()
const m = computed(() => qrMatrix(props.text))
</script>

<template><svg v-if="m" class="qr" :viewBox="`0 0 ${m.length + 8} ${m.length + 8}`" role="img" :aria-label="label" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="#fff" /><path :d="qrPath(m)" fill="#000" /></svg></template>
