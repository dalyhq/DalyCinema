<script setup lang="ts">
import type { SetupStep } from '~/api/types'
import { NuxtLink } from '#components'
import { ApiFailure, api } from '~/api/client'
// Обзор: что ждёт решения, кто что смотрит, хватает ли места
const { t, locale } = useI18n()
const fmt = useFmt()
const board = useAdmin()
const ui = useUi()
const o = computed(() => board.overview)
/** Сервер старше сайта: обзора у него ещё нет, остальное управление работает */
const old = computed(() => board.error instanceof ApiFailure && board.error.status === 404)

const ICONS = { people: 'ph:user-plus', requests: 'ph:hand-waving', jobs: 'ph:warning-circle', sources: 'ph:plugs-connected', changed: 'ph:warning-circle', plugins: 'ph:puzzle-piece', agent: 'ph:house-line', files: 'ph:file-magnifying-glass', space: 'ph:hard-drives', follow: 'ph:binoculars', backup: 'ph:floppy-disk', tmdb: 'ph:key', model: 'ph:thumbs-up', reports: 'ph:flag', problems: 'ph:bug' }
const days = computed(() => (o.value?.activity ?? []).map((d, i, all) => ({
  key: d.date, value: d.ms, name: fmt.date(d.date, { weekday: 'short', day: 'numeric', month: 'long' }),
  tick: i % 3 === (all.length - 1) % 3 ? fmt.date(d.date, { day: 'numeric', month: 'short' }) : '',
  text: d.ms ? `${fmt.runtime(d.ms)}, ${t('ovw.people', d.people)}` : t('ovw.nobody'),
})))
const total = computed(() => (o.value?.activity ?? []).reduce((n, d) => n + d.ms, 0))
const n = (v: number) => v.toLocaleString(locale.value)

const STEPS: Record<SetupStep['key'], string> = { library: '/admin/libraries/new', tmdb: '/admin/settings/info#tmdbKey', source: '/admin/sources/new', people: '/admin/people/invites?new=1', model: '/admin/taste' }
const left = computed(() => o.value?.setup?.filter(s => !s.done).length ?? 0)
const { busy, act } = useAct()
const hide = () => act(async () => {
  await api.patch('/admin/settings', { setupHidden: true })
  await board.refresh()
  ui.toast(t('ovw.setupHidden'), { action: t('act.undo'), onAction: () => act(async () => { await api.patch('/admin/settings', { setupHidden: false }); await board.refresh() }) })
})
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.overview') }}</h1></div>
    <StateBlock v-if="old && !o" icon="ph:hard-drives" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="board.error && !o" :error="board.error" @retry="board.refresh" />
    <div v-if="o" class="over">
      <div class="over__main">
        <section v-if="o.setup" class="sect">
          <div class="over__head"><h2 class="sect__title">{{ $t('ovw.setup') }}</h2><button type="button" class="link" :disabled="busy" @click="hide">{{ $t('ovw.hide') }}</button></div>
          <p class="sect__lead">{{ $t('ovw.setupLeft', { a: o.setup.length - left, b: o.setup.length }) }}</p>
          <div class="lines"><component :is="s.done ? 'div' : NuxtLink" v-for="s in o.setup" :key="s.key" class="line" :class="{ 'line--btn': !s.done }" :to="s.done ? undefined : STEPS[s.key]"><Ic class="line__ic" :class="{ 'text-amber!': s.done }" :n="s.done ? 'ph:check-circle-fill' : 'ph:circle'" /><span class="line__main"><span class="line__name" :class="{ 'text-fg-3': s.done }">{{ $t(`ovw.step.${s.key}`) }}</span><span class="line__meta"><Dots :parts="[s.done ? $t('ovw.done') : $t(`ovw.stepNote.${s.key}`), !s.done && s.optional && $t('ovw.optional')]" /></span></span><Ic v-if="!s.done" n="ph:caret-right" class="text-fg-4" /></component></div>
        </section>
        <section class="sect" :aria-label="$t('ovw.attention')">
          <h2 class="sect__title mb-2">{{ $t(o.attention.length ? 'ovw.attention' : 'ovw.calm') }}</h2>
          <p v-if="!o.attention.length" class="sect__lead mb-0!">{{ $t('ovw.calmText') }}</p>
          <div v-else class="lines"><NuxtLink v-for="a in o.attention" :key="a.key" class="line line--btn att" :to="a.link"><PluginIcon v-if="a.icon" :icon="a.icon" :size="20" /><Ic v-else class="line__ic" :class="{ 'text-danger!': a.level === 'error', 'text-fg-1!': a.level === 'warn' }" :n="ICONS[a.kind] ?? 'ph:info'" /><span class="line__main"><span class="line__name whitespace-normal!">{{ a.text }}</span></span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink></div>
        </section>
        <section class="sect"><h2 class="sect__title mb-2">{{ $t('ovw.playing') }}</h2>
          <p v-if="!o.playing.length" class="sect__lead mb-0!">{{ $t('ovw.idle') }}</p>
          <div v-else class="lines"><PlayingRow v-for="p in o.playing" :key="p.id" :p="p" @stopped="board.dropPlaying(p)" /></div>
        </section>
        <section class="sect"><div class="over__head"><h2 class="sect__title">{{ $t('ovw.activity') }}</h2><span class="line__meta">{{ total ? $t('ovw.activityTotal', { time: fmt.runtime(total) }) : '' }}</span></div>
          <BarChart v-if="total" class="mt-4" :label="$t('ovw.activity')" :points="days" />
          <p v-else class="sect__lead mb-0!">{{ $t('ovw.noActivity') }}</p>
        </section>
      </div>
      <div class="over__side">
        <section class="sect"><h2 class="sect__title mb-3">{{ $t('admin.storage') }}</h2><NuxtLink v-for="d in o.storage" :key="d.path" class="disk" to="/admin/system"><span class="disk__top"><span class="disk__name">{{ d.path }}</span><span class="line__meta" :class="{ 'text-danger!': d.freeBytes / d.totalBytes < 0.03 }">{{ $t('ovw.free', { a: fmt.size(d.freeBytes) }) }}</span></span><span class="progress"><i :class="d.freeBytes / d.totalBytes < 0.03 ? 'bg-danger!' : 'bg-fg-3!'" :style="{ width: `${(1 - d.freeBytes / d.totalBytes) * 100}%` }" /></span></NuxtLink></section>
        <section class="sect"><h2 class="sect__title mb-2">{{ $t('ovw.counts') }}</h2><dl class="tally"><div><dt>{{ $t('nav.movies') }}</dt><dd>{{ n(o.counts.movies) }}</dd></div><div><dt>{{ $t('nav.series') }}</dt><dd>{{ n(o.counts.series) }}</dd></div><div><dt>{{ $t('title.episodes') }}</dt><dd>{{ n(o.counts.episodes) }}</dd></div><div><dt>{{ $t('adm.group.people') }}</dt><dd>{{ n(o.counts.people) }}</dd></div></dl></section>
        <section v-if="o.recent.length" class="sect"><h2 class="sect__title mb-3">{{ $t('ovw.recent') }}</h2><ul class="recent"><li v-for="r in o.recent.slice(0, 8)" :key="r.titleId"><NuxtLink :to="`/title/${r.titleId}`" :aria-label="`${r.title}, ${fmt.ago(r.addedAt)}`" :title="`${r.title}, ${fmt.ago(r.addedAt)}`"><Art :src="r.posterUrl" :w="120" title="" /></NuxtLink></li></ul></section>
      </div>
    </div>
  </div>
</template>
