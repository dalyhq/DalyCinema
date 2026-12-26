<script setup lang="ts">
import type { Flow } from '~/api/types'
// Одной строкой: гладко или кто мешал и как долго
const props = defineProps<{ f: Pick<Flow, 'smooth' | 'trouble'> }>()
const fmt = useFmt()
const worst = computed(() => worstOf(props.f))
</script>

<template><span class="line__meta" :class="{ 'text-fg-2!': worst }">{{ worst ? $t('flow.verdict', { why: $t(`flow.why.${worst.kind}`), n: worst.share.toLocaleString(fmt.locale.value, { style: 'percent', maximumFractionDigits: 0 }) }) : f.smooth ? $t('flow.smooth') : $t('flow.short') }}</span></template>
