<script setup lang="ts">
import type { ScheduleRow } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<ScheduleRow[]>('/admin/schedule'))
const { old } = useOldServer(error)
const visible = useDocumentVisibility()
let turn = 0
useIntervalFn(() => { if (visible.value === 'visible' && (data.value?.some(r => r.running) || ++turn % 5 === 0)) reload() }, 2000)
const { busy, act } = useAct()
const run = (r: ScheduleRow) => act(async () => { await api.post(`/admin/schedule/${r.key}/run`); await reload() }, t('srv.started', { name: r.name }))
const ICONS: Record<string, string> = { scan: 'ph:folder-open', metadata: 'ph:article', follow: 'ph:binoculars', space: 'ph:hard-drives', cleanup: 'ph:broom', backup: 'ph:floppy-disk' }
const every = (ms: number) => { const m = Math.round(ms / 60_000); return m === 1440 ? t('srv.everyDay') : m === 60 ? t('srv.everyHour') : m === 1 ? t('srv.everyMinute') : m % 1440 === 0 ? t('srv.everyDays', { n: m / 1440 }, m / 1440) : m % 60 === 0 ? t('srv.everyHours', { n: m / 60 }, m / 60) : t('srv.everyMinutes', { n: m }, m) }
const took = (ms: number) => (ms < 60_000 ? t('plg.sec', { s: decimal(ms / 1000, fmt.locale.value) }) : fmt.runtime(ms))
const next = (iso: string) => {
  const min = Math.round((Date.parse(iso) - Date.now()) / 60_000)
  if (min < 1) return t('srv.soon')
  const r = new Intl.RelativeTimeFormat(fmt.locale.value, { numeric: 'always' })
  return t('srv.next', { when: min < 60 ? r.format(min, 'minute') : min < 2880 ? r.format(Math.round(min / 60), 'hour') : r.format(Math.round(min / 1440), 'day') })
}
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.schedule') }}</h1></div>
    <p class="sect__lead">{{ $t('srv.scheduleNote') }}</p>
    <StateBlock v-if="old" icon="ph:clock" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <div v-else class="lines"><div v-for="r in data ?? []" :key="r.key" class="line sched"><PluginIcon v-if="r.icon || r.key.startsWith('plugin')" :icon="r.icon" ability="schedule" :size="32" /><span v-else class="grid size-8 flex-none place-items-center"><Ic class="line__ic" :n="ICONS[r.key] ?? 'ph:clock'" /></span><span class="line__main"><span class="line__name whitespace-normal!">{{ r.name }}</span><span v-if="r.note" class="line__meta text-fg-2!">{{ r.note }}</span><span class="line__meta"><Dots :parts="[every(r.everyMs), r.lastAt ? $t('srv.was', { ago: fmt.ago(r.lastAt) }) : $t('srv.neverRan'), r.lastMs != null && r.lastMs >= 100 && $t('srv.took', { time: took(r.lastMs) }), !r.running && r.nextAt && next(r.nextAt)]" /></span><span v-if="r.lastError" class="line__meta text-danger! wrap-anywhere">{{ r.lastError }}</span></span>
      <span v-if="r.running" class="line__meta flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('srv.running') }}</span><button v-else type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('srv.run')}: ${r.name}`" @click="run(r)"><Ic n="ph:play" /><span>{{ $t('srv.run') }}</span></button></div></div>
  </div>
</template>
