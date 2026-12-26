<script setup lang="ts">
import type { AnimeSchedule } from '~/api/types'
import { api } from '~/api/client'
// Что выходит во всём аниме. «Все» — по одному дню: серий до сотни; «Моё» — вся неделя сразу
const { t } = useI18n()
const fmt = useFmt()
const route = useRoute()
useHead({ title: () => t('anime.schedule') })
const { now } = useAiring()
const shift = ref(0)
const start = computed(() => weekStart(new Date(), shift.value))
const last = computed(() => new Date(start.value.getFullYear(), start.value.getMonth(), start.value.getDate() + 6))
const end = computed(() => new Date(start.value.getFullYear(), start.value.getMonth(), start.value.getDate() + 7))
const { data, error, pending, reload } = useLoad(s => api.get<AnimeSchedule>('/anime/schedule', { from: start.value.toISOString(), to: end.value.toISOString() }, s), [shift])
// AniList ответил не на всё: спросим ещё, пока страница открыта
useIntervalFn(() => { if (data.value && !data.value.ready && !pending.value) reload() }, 10_000)

const mine = computed(() => route.query.my === '1')
const show = (my: boolean) => navigateTo({ query: my ? { my: '1' } : {} }, { replace: true })
const days = computed(() => airingDays((data.value?.items ?? []).filter(x => !mine.value || x.mine), start.value))
const today = computed(() => dayKey(now.value))
const picked = ref(today.value)
watch(shift, () => { picked.value = shift.value ? dayKey(start.value) : today.value })
const shown = computed(() => days.value.filter(d => (mine.value ? d.items.length : d.key === picked.value)))
const span = computed(() => new Intl.DateTimeFormat(fmt.locale.value, { day: 'numeric', month: 'long' }).formatRange(start.value, last.value))
const cap = (s: string) => s[0]!.toLocaleUpperCase(fmt.locale.value) + s.slice(1)
const short = (d: Date) => cap(d.toLocaleDateString(fmt.locale.value, { weekday: 'short' }))
const long = (key: string, d: Date) => `${key === today.value ? `${t('anime.todayDay')}, ` : ''}${key === today.value ? d.toLocaleDateString(fmt.locale.value, { weekday: 'long' }) : cap(d.toLocaleDateString(fmt.locale.value, { weekday: 'long' }))}, ${d.toLocaleDateString(fmt.locale.value, { day: 'numeric', month: 'long' })}`
</script>

<template>
  <div class="page--plain">
    <div class="page__head page__head--week">
      <h1 class="page__title">{{ $t('anime.schedule') }}</h1>
      <div class="cal__nav"><button type="button" class="icon-btn" :aria-label="$t('calendar.prev')" @click="shift--"><Ic n="ph:caret-left" /></button><span class="cal__span" aria-live="polite">{{ span }}</span><button type="button" class="icon-btn" :aria-label="$t('calendar.next')" @click="shift++"><Ic n="ph:caret-right" /></button><button v-if="shift" type="button" class="btn btn--text" @click="shift = 0">{{ $t('calendar.today') }}</button></div>
      <button type="button" class="chip scope" :aria-pressed="mine" @click="show(!mine)">{{ $t('anime.mine') }}</button>
    </div>
    <div v-if="!mine" class="adays scroll-x" role="radiogroup" :aria-label="$t('anime.day')">
      <button v-for="d in days" :key="d.key" type="button" role="radio" class="aday" :class="{ 'is-today': d.key === today }" :aria-checked="d.key === picked" :aria-label="long(d.key, d.date)" @click="picked = d.key"><span>{{ short(d.date) }}</span><b>{{ d.date.getDate() }}</b></button>
    </div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data" class="airs" aria-busy="true"><div v-for="n in 12" :key="n" class="air"><span class="sk air__img" /><span class="grid content-start gap-2"><span class="sk h-4 w-1/3" /><span class="sk h-4 w-4/5" /><span class="sk h-3 w-1/2" /></span></div></div>
    <StateBlock v-else-if="!data.ready && !data.items.length" :title="$t('anime.silent')" :text="$t('anime.silentText')"><button type="button" class="btn btn--ghost" @click="reload"><Ic n="ph:arrow-clockwise" /><span>{{ $t('act.retry') }}</span></button></StateBlock>
    <StateBlock v-else-if="mine && !shown.length" :title="$t('calendar.empty')" :text="$t('anime.mineEmpty')"><button type="button" class="btn btn--ghost" @click="show(false)">{{ $t('anime.showAll') }}</button></StateBlock>
    <template v-else>
      <section v-for="d in shown" :key="d.key" class="airday" :aria-busy="pending">
        <h2 class="airday__title" :class="{ 'is-today': d.key === today }">{{ long(d.key, d.date) }}</h2>
        <div v-if="d.items.length" class="airs"><AiringRow v-for="a in d.items" :key="`${discoverKey(a.item)}-${a.item.titleId}-${a.episode}`" :a="a" :plain="mine" /></div>
        <p v-else class="field__hint">{{ $t('anime.dayEmpty') }}</p>
      </section>
    </template>
  </div>
</template>
