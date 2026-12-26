<script setup lang="ts">
import type { CalendarItem } from '~/api/types'
import { api } from '~/api/client'
// Неделя: на компьютере семь столбцов, на телефоне — список по дням
const { t } = useI18n()
const fmt = useFmt()
const { hidden } = useSpoilers()
useHead({ title: t('nav.calendar') })
const shift = ref(0)
const start = computed(() => weekStart(new Date(), shift.value))
const end = computed(() => new Date(start.value.getFullYear(), start.value.getMonth(), start.value.getDate() + 6))
const { data, error, pending, reload } = useLoad(s => api.get<CalendarItem[]>('/calendar', { from: dayKey(start.value), to: dayKey(end.value) }, s), [shift])
const days = computed(() => calendarDays(data.value ?? [], start.value))
const today = dayKey(new Date())
const span = computed(() => new Intl.DateTimeFormat(fmt.locale.value, { day: 'numeric', month: 'long' }).formatRange(start.value, end.value))
const relative = (key: string, date: Date) => {
  const diff = Math.round((date.getTime() - dayDate(today).getTime()) / 86_400_000)
  const name = Math.abs(diff) <= 1 ? new Intl.RelativeTimeFormat(fmt.locale.value, { numeric: 'auto' }).format(diff, 'day') : date.toLocaleDateString(fmt.locale.value, { weekday: 'long' })
  return name[0]!.toLocaleUpperCase(fmt.locale.value) + name.slice(1)
}
</script>

<template>
  <div class="page--plain">
    <div class="page__head"><h1 class="page__title">{{ $t('nav.calendar') }}</h1>
      <div class="cal__nav"><button type="button" class="icon-btn" :aria-label="$t('calendar.prev')" @click="shift--"><Ic n="ph:caret-left" /></button><span class="cal__span" aria-live="polite">{{ span }}</span><button type="button" class="icon-btn" :aria-label="$t('calendar.next')" @click="shift++"><Ic n="ph:caret-right" /></button><button v-if="shift" type="button" class="btn btn--text" @click="shift = 0">{{ $t('calendar.today') }}</button></div></div>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <template v-else>
      <StateBlock v-if="data && !data.length && !pending" :title="$t('calendar.empty')" :text="$t('calendar.emptyText')" />
      <div v-else class="cal" :aria-busy="pending">
        <section v-for="d in days" :key="d.key" class="cal__day" :class="{ 'is-today': d.key === today, 'is-empty': !d.entries.length }">
          <h2 class="cal__head"><b>{{ d.date.getDate() }}</b><span>{{ relative(d.key, d.date) }}</span></h2>
          <template v-if="!data"><div v-for="n in 2" :key="n" class="sk cal__sk" /></template>
          <NuxtLink v-for="e in d.entries" :key="e.key" class="cal__item" :class="`is-${e.state}`" :to="`/title/${e.title.id}`">
            <span class="cal__img" :class="{ spoil: hidden(e.episode) }"><Spoiler v-if="hidden(e.episode)" :id="e.episode!.id" /><Art :src="e.episode?.still ?? e.title.backdrop ?? e.title.poster" :w="240" title="" /></span>
            <span class="cal__text">
              <span class="cal__title">{{ e.title.title }}</span>
              <span class="cal__sub">{{ !e.episode ? fmt.kind(e.title) : e.numbers.length > 1 ? $t('calendar.many', { season: e.episode.season, list: ranges(e.numbers) }) : [fmt.seasonEp(e.episode.season, e.episode.number), !hidden(e.episode) && e.episode.title].filter(Boolean).join(' · ') }}</span>
              <span v-if="e.state !== 'upcoming'" class="cal__state">{{ $t(`calendar.${e.state}`) }}</span>
            </span>
          </NuxtLink>
        </section>
      </div>
    </template>
  </div>
</template>
