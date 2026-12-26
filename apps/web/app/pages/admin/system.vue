<script setup lang="ts">
import type { AppFile, SystemInfo } from '~/api/types'
import { api } from '~/api/client'
// Только состояние: всё, что меняют, — в «Настройках»
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { data: sys, error, reload } = useLoad(() => api.get<SystemInfo>('/admin/system'))
const visible = useDocumentVisibility()
useIntervalFn(() => { if (visible.value === 'visible') reload() }, 5000)
const tight = (d: SystemInfo['storage'][number]) => d.freeBytes / d.totalBytes < 0.03
const n = (x: number) => x.toLocaleString(fmt.locale.value)
const hw = (x: string) => (x === 'software' ? t('admin.cpu') : x)
/** Какая сборка лежит в папке и с какого дня */
const aboutApp = (p: AppFile['platform']) => { const a = sys.value?.apps?.items.find(x => x.platform === p); return a ? [a.version, fmt.size(a.sizeBytes), fmt.date(a.publishedAt)] : [t('srv.noApp')] }
/** Для сообщения о поломке: без имён и адресов */
async function copy() {
  const s = sys.value!
  const text = [`DalyCinema ${s.version}`, `ffmpeg: ${s.ffmpeg ?? '—'}`, `video: ${s.hwaccel.active} (${s.hwaccel.available.join(', ')})`, `browser: ${navigator.userAgent}`].join('\n')
  try { await navigator.clipboard.writeText(text); ui.toast(t('srv.copied')) }
  catch { ui.toast(t('srv.copyFailed')) }
}
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.system') }}</h1></div>
    <ErrorBlock v-if="error && !sys" :error="error" @retry="reload" />
    <template v-if="sys">
      <section class="sect"><h2 class="sect__title mb-3">{{ $t('admin.storage') }}</h2><div v-for="d in sys.storage" :key="d.path" class="disk"><div class="disk__top"><span class="disk__name">{{ d.path }}</span><span class="line__meta" :class="{ 'text-danger!': tight(d) }">{{ $t('admin.free', { a: fmt.size(d.freeBytes), b: fmt.size(d.totalBytes) }) }}</span></div><span class="progress" role="img" :aria-label="$t('srv.usedPct', { n: Math.round((1 - d.freeBytes / d.totalBytes) * 100) })"><i :class="tight(d) ? 'bg-danger!' : 'bg-fg-3!'" :style="{ width: `${(1 - d.freeBytes / d.totalBytes) * 100}%` }" /></span></div>
        <div v-if="sys.cache" class="disk"><div class="disk__top"><span class="disk__name">{{ $t('srv.cache') }}</span><span class="line__meta">{{ $t('srv.cacheOf', { a: fmt.size(sys.cache.usedBytes), b: fmt.size(sys.cache.limitBytes) }) }}</span></div><span class="progress"><i class="bg-fg-3!" :style="{ width: `${Math.min(100, (sys.cache.usedBytes / Math.max(1, sys.cache.limitBytes)) * 100)}%` }" /></span><p class="field__hint">{{ $t('srv.cacheNote') }} <NuxtLink class="link" to="/admin/settings/downloads#cacheLimitGb">{{ $t('adm.page.downloads') }}</NuxtLink></p></div></section>
      <section class="sect"><h2 class="sect__title mb-3">{{ $t('admin.server') }}</h2><dl class="tally max-w-[560px]"><div><dt>{{ $t('admin.version') }}</dt><dd>{{ sys.version }}<a v-if="sys.update" class="link ml-3" :href="sys.update.url" target="_blank" rel="noopener">{{ $t('srv.newer', { version: sys.update.version }) }}</a></dd></div><div><dt>{{ $t('admin.uptime') }}</dt><dd>{{ fmt.runtime(sys.uptimeMs) }}</dd></div><div><dt>ffmpeg</dt><dd :class="{ 'text-danger': !sys.ffmpeg }">{{ sys.ffmpeg ?? $t('admin.noFfmpeg') }}</dd></div><div><dt>{{ $t('admin.hw') }}</dt><dd>{{ hw(sys.hwaccel.active) }}</dd></div><div v-if="sys.hwaccel.available.some(x => x !== sys!.hwaccel.active)"><dt>{{ $t('srv.hwCan') }}</dt><dd>{{ sys.hwaccel.available.filter(x => x !== sys!.hwaccel.active).map(hw).join(', ') }}</dd></div></dl>
        <button type="button" class="btn btn--text -ml-3 mt-2" @click="copy"><Ic n="ph:copy" /><span>{{ $t('srv.copyInfo') }}</span></button></section>
      <section v-if="sys.apps" class="sect"><h2 class="sect__title mb-3">{{ $t('apps.title') }}</h2><dl class="tally max-w-[560px]"><div v-for="(name, p) in APP_NAMES" :key="p"><dt>{{ name }}</dt><dd><Dots :parts="aboutApp(p)" /></dd></div></dl>
        <p class="field__hint mt-2">{{ $t(sys.apps.releases ? 'srv.appsAuto' : 'srv.appsDir') }} <span class="break-all">{{ sys.apps.dir }}</span></p><p v-if="!sys.apps.releases && sys.apps.items.length < Object.keys(APP_NAMES).length" class="field__hint">{{ $t('srv.appsNote') }}</p></section>
      <section class="sect"><h2 class="sect__title mb-3">{{ $t('ovw.counts') }}</h2><dl class="tally max-w-[560px]"><div><dt>{{ $t('nav.movies') }}</dt><dd>{{ n(sys.counts.movies) }}</dd></div><div><dt>{{ $t('nav.series') }}</dt><dd>{{ n(sys.counts.series) }}</dd></div><div><dt>{{ $t('srv.episodes') }}</dt><dd>{{ n(sys.counts.episodes) }}</dd></div><div><dt>{{ $t('lib.files') }}</dt><dd>{{ n(sys.counts.files) }}</dd></div></dl></section>
    </template>
  </div>
</template>
