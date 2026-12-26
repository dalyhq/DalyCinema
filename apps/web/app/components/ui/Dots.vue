<script setup lang="ts">
// «2023 · 16+ · Драма»: пустые части пропускаются вместе с точкой. Пробелы — снаружи скрытой точки: иначе чтение с экрана слепит соседей
const props = defineProps<{ parts: (string | number | null | undefined | false)[], rating?: number | null }>()
const list = computed(() => props.parts.filter(p => p || p === 0) as (string | number)[])
const fmt = useFmt()
</script>

<template><template v-for="(p, i) in list" :key="i"><template v-if="i">{{ ' ' }}<span class="sep" aria-hidden="true">·</span>{{ ' ' }}</template>{{ p }}</template><template v-if="rating"><template v-if="list.length">{{ ' ' }}<span class="sep" aria-hidden="true">·</span>{{ ' ' }}</template><Ic n="ph:star-fill" class="star" />{{ fmt.rating(rating) }}</template></template>
