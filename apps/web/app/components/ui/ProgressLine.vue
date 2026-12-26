<script setup lang="ts">
const props = defineProps<{ value: number, label?: string }>()
const pct = computed(() => clamp(props.value * 100, 0, 100))
</script>

<template><span class="progress" role="progressbar" :aria-label="label ?? $t('fmt.progress')" aria-valuemin="0" aria-valuemax="100" :aria-valuenow="Math.round(pct)"><i :style="{ width: `${pct.toFixed(1)}%` }" /></span></template>
