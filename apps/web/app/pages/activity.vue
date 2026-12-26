<script setup lang="ts">
import type { HistoryItem, Page, Stats } from '~/api/types'
import { api } from '~/api/client'
const { t, tm, rt } = useI18n()
const fmt = useFmt()
useHead({ title: t('nav.activity') })
const period = ref<'month' | 'year' | 'all'>('month')
const { data: s, error, reload } = useLoad(sig => api.get<Stats>('/stats', { period: period.value, tz: Intl.DateTimeFormat().resolvedOptions().timeZone }, sig), [period])
const { data: recaps } = useLoad(sig => api.get<number[]>('/recap/years', {}, sig))
const maxDay = computed(() => Math.max(1, ...(s.value?.timeline.map(x => x.ms) ?? [])))
const maxGenre = computed(() => Math.max(1, ...(s.value?.genres.map(x => x.ms) ?? [])))
const maxHour = computed(() => Math.max(1, ...(s.value?.hours.flat() ?? [])))
const days = computed(() => (tm('activity.days') as string[]).map(d => rt(d)))
const barName = (x: Stats['timeline'][number]) => fmt.date(x.date, period.value === 'month' ? { day: 'numeric', month: 'long' } : { month: 'long', year: 'numeric' })

const items = shallowRef<HistoryItem[]>([])
const cursor = ref<string | null>(null)
const loading = ref(true)
const { act, busy } = useAct()
const more = async () => { loading.value = true; await act(async () => { const p = await api.get<Page<HistoryItem>>('/history', { cursor: cursor.value }); items.value = [...items.value, ...p.items]; cursor.value = p.nextCursor ?? null }); loading.value = false }
more()
const removing = shallowRef<HistoryItem | null>(null)
const removeOpen = ref(false)
const forget = () => act(async () => { const { id } = removing.value!; await api.del(`/history/${id}`); items.value = items.value.filter(i => i.id !== id); removeOpen.value = false; reload() })
const groups = computed(() => {
  const out: { day: string, items: HistoryItem[] }[] = []
  for (const i of items.value) {
    const day = fmt.date(i.startedAt, { weekday: 'long', day: 'numeric', month: 'long' })
    if (out.at(-1)?.day === day) out.at(-1)!.items.push(i)
    else out.push({ day, items: [i] })
  }
  return out
})
</script>

<template>
  <div class="page--plain">
    <div class="page__head"><h1 class="page__title">{{ $t('nav.activity') }}</h1><div class="seg" role="radiogroup" :aria-label="$t('activity.period')"><button v-for="x in (['month', 'year', 'all'] as const)" :key="x" type="button" role="radio" :aria-checked="period === x" @click="period = x">{{ $t(`activity.${x}`) }}</button></div></div>
    <p v-if="recaps?.length" class="mb-6 -ml-2.5 flex flex-wrap"><NuxtLink v-for="y in recaps" :key="y" class="btn btn--text" :to="`/recap/${y}`"><Ic n="ph:play" />{{ $t('recap.of', { year: y }) }}</NuxtLink></p>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else-if="!s" class="sk h-24" aria-busy="true" />
    <StateBlock v-else-if="!s.watchedMs && !items.length" :title="$t('activity.empty')" :text="$t('activity.emptyText')" />
    <template v-else>
      <div class="nums">
        <div><p class="num__v">{{ fmt.runtime(s.watchedMs) || '0' }}</p><p class="num__l">{{ $t('activity.watched') }}</p></div>
        <div><p class="num__v">{{ s.movies }}</p><p class="num__l">{{ $t('n.movies', s.movies).replace(/^\S+\s/, '') }}</p></div>
        <div><p class="num__v">{{ s.episodes }}</p><p class="num__l">{{ $t('n.episodes', s.episodes).replace(/^\S+\s/, '') }}</p></div>
        <div><p class="num__v">{{ s.streakDays }}</p><p class="num__l">{{ $t('n.streak', s.streakDays).replace(/^\S+\s/, '') }}</p></div>
      </div>
      <section v-if="s.timeline.length" class="sect"><h2 class="sect__title mb-5">{{ $t(period === 'month' ? 'activity.byDay' : 'activity.byMonth') }}</h2>
        <div class="bars"><div v-for="x in s.timeline" :key="x.date" class="bar" tabindex="0" :aria-label="`${barName(x)}: ${fmt.runtime(x.ms) || 0}`"><i :style="{ height: `${x.ms / maxDay * 86}%` }" /><span class="bar__tip">{{ barName(x) }} · {{ fmt.runtime(x.ms) || '0' }}</span></div></div>
        <div class="bars__axis"><span>{{ barName(s.timeline[0]!) }}</span><span>{{ barName(s.timeline.at(-1)!) }}</span></div></section>
      <div class="two">
        <section v-if="s.genres.length" class="sect"><h2 class="sect__title mb-3">{{ $t('admin.f.genres') }}</h2><div v-for="g in s.genres.slice(0, 8)" :key="g.name" class="hbar"><span>{{ g.name }}</span><span class="hbar__t"><i :style="{ width: `${g.ms / maxGenre * 100}%` }" /></span><span class="hbar__v">{{ fmt.runtime(g.ms) }}</span></div></section>
        <section class="sect"><h2 class="sect__title mb-4">{{ $t('activity.when') }}</h2>
          <div class="heat" role="img" :aria-label="$t('activity.when')"><template v-for="(row, d) in s.hours" :key="d"><span>{{ days[d] }}</span><i v-for="(ms, h) in row" :key="h" :style="{ opacity: ms ? 0.18 + 0.82 * ms / maxHour : 0.06 }" :title="`${days[d]}, ${h}:00 — ${fmt.runtime(ms) || 0}`" /></template><span /><span v-for="h in 24" :key="`h${h}`" class="text-center">{{ (h - 1) % 6 === 0 ? h - 1 : '' }}</span></div></section>
      </div>
    </template>
    <section v-if="groups.length" class="sect"><h2 class="sect__title mb-3">{{ $t('activity.history') }}</h2>
      <div v-for="g in groups" :key="g.day" class="mb-6"><h3 class="field__label mb-2 first-letter:uppercase">{{ g.day }}</h3>
        <div class="lines"><div v-for="i in g.items" :key="i.id" class="hist"><NuxtLink class="line line--btn" :to="`/title/${i.title.id}`"><span class="hist__img relative overflow-hidden"><Art :src="i.episode?.still ?? i.title.backdrop" :w="120" title="" class="size-full object-cover" /></span><span class="line__main"><span class="line__name">{{ i.title.title }}</span><span class="line__meta"><Dots :parts="[i.episode && fmt.seasonEp(i.episode.season, i.episode.number), i.completed ? $t('activity.completed') : fmt.runtime(i.watchedMs)]" /></span></span><span class="line__meta">{{ new Date(i.startedAt).toLocaleTimeString(fmt.locale.value, { hour: '2-digit', minute: '2-digit' }) }}</span></NuxtLink><button type="button" class="icon-btn" :aria-label="$t('activity.forget')" :title="$t('activity.forget')" @click="removing = i; removeOpen = true"><Ic n="ph:x" /></button></div></div></div>
      <button v-if="cursor" type="button" class="btn btn--ghost" :disabled="loading" @click="more">{{ $t('act.more') }}</button></section>
    <Confirm v-model:open="removeOpen" :title="$t('activity.forgetQ', { title: removing?.title.title })" :text="$t('activity.forgetText')" :action="$t('activity.forget')" :busy="busy" @confirm="forget" />
  </div>
</template>
