<script setup lang="ts">
import type { AnimeSchedule } from '~/api/types'
import { api } from '~/api/client'
// «Сегодня выходят»: место занято сразу, и полки под ней не прыгают
const day = new Date()
const from = new Date(day.getFullYear(), day.getMonth(), day.getDate())
const to = new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1)
const { data, error } = useLoad(s => api.get<AnimeSchedule>('/anime/schedule', { from: from.toISOString(), to: to.toISOString() }, s))
// Своё — первым, дальше по времени
const items = computed(() => (data.value ? [...data.value.items].sort((a, b) => Number(b.mine) - Number(a.mine)) : []))
</script>

<template>
  <ShelfRow v-if="!error && (!data || items.length)" class="today" :title="$t('anime.today')" to="/anime/schedule">
    <template v-if="!data"><div v-for="n in 9" :key="n" class="card card--poster" aria-hidden="true"><span class="card__link"><span class="sk card__media" /><span class="card__title">&nbsp;</span><span class="card__sub">&nbsp;</span></span></div></template>
    <AirCard v-for="a in items" :key="`${discoverKey(a.item)}-${a.item.titleId}-${a.episode}`" :a="a" />
  </ShelfRow>
</template>
