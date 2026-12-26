<script setup lang="ts">
import type { SourceReport, SourceVisit } from '~/api/types'
import { api } from '~/api/client'
// Проверка источника по названию: что он спросил у сайта, сколько ждал, что нашёл и что сервер отбросил и почему
const props = defineProps<{ id: string, /** сохранить правку перед проверкой; false — не вышло */ before?: () => Promise<boolean>, label?: string }>()
const { t } = useI18n()
const fmt = useFmt()
const q = useLocalStorage('dc_source_q', '')
const looking = ref(false)
const seen = shallowRef<SourceReport | null>(null)
const failure = ref('')
async function look() {
  if (!q.value.trim() || (props.before && !await props.before())) return
  looking.value = true
  failure.value = ''
  try { seen.value = await api.post<SourceReport>(`/admin/indexers/${props.id}/try`, { q: q.value.trim() }) }
  catch (e) { seen.value = null; failure.value = fmt.error(e) }
  looking.value = false
}
const sec = (ms: number) => t('plg.sec', { s: decimal(ms / 1000, fmt.locale.value, ms < 1000 ? 2 : 1) })
/** Адрес без схемы и с читаемыми буквами: он здесь для глаз */
function address(v: SourceVisit) {
  const short = v.url.replace(/^https?:\/\//, '')
  try { return decodeURIComponent(short) } catch { return short }
}
const bad = (v: SourceVisit) => !!v.error || (v.status ?? 0) >= 400
const facts = (v: SourceVisit) => (v.cached ? [t('check.cached')] : [v.status, v.waitMs >= 50 && t('check.waited', { time: sec(v.waitMs) }), t('check.took', { time: sec(v.tookMs) }), !!v.bytes && fmt.size(v.bytes)])
</script>

<template>
  <div>
    <form class="flex gap-2" @submit.prevent="look"><input v-model="q" class="input input--sm min-w-0 flex-1" type="search" :placeholder="$t('source.tryQuery')" :aria-label="$t('source.tryQuery')"><button class="btn btn--ghost h-10! flex-none" :disabled="looking || !q.trim()"><Ic :n="looking ? 'ph:circle-notch' : 'ph:pulse'" :class="{ spin: looking }" /><span>{{ label ?? $t('admin.test') }}</span></button></form>
    <p v-if="failure" class="err mt-4" role="alert">{{ failure }}</p>
    <p v-else-if="!seen" class="field__hint mt-3">{{ $t('check.note') }}</p>
    <div v-else class="strial" :class="{ 'is-old': looking }">
      <p class="text-sm wrap-anywhere" :class="seen.ok ? 'text-fg-2' : 'text-danger'" role="status">{{ seen.ok ? $t(seen.good ? 'check.found' : seen.bad ? 'check.foundBad' : 'check.nothing', { n: seen.good, bad: seen.bad, time: sec(seen.tookMs) }, seen.good) : sentence(seen.error || $t('err.common')) }}</p>
      <p v-if="seen.title" class="line__meta">{{ $t('check.as', { title: [seen.title.name, seen.title.year].filter(Boolean).join(', ') }) }}</p>
      <details v-if="seen.steps.length" class="fold" :open="!seen.ok || !seen.good">
        <summary>{{ $t('check.visits', { n: seen.steps.length }, seen.steps.length) }}<Ic n="ph:caret-down" /></summary>
        <ol class="lines strial__list"><li v-for="(v, i) in seen.steps" :key="i" class="strial__row"><span class="strial__url"><b>{{ v.method }}</b> {{ address(v) }}</span><span class="line__meta" :class="{ 'text-danger!': bad(v) }"><Dots :parts="facts(v)" /></span><span v-if="v.error" class="line__meta text-danger! whitespace-normal! wrap-anywhere">{{ v.error }}</span></li></ol>
      </details>
      <details v-if="seen.dropped.length" class="fold" :open="!seen.good">
        <summary>{{ $t('check.dropped', { n: seen.bad }, seen.bad) }}<Ic n="ph:caret-down" /></summary>
        <ul class="lines strial__list"><li v-for="(d, i) in seen.dropped" :key="i" class="strial__row"><span class="strial__name">{{ d.title || $t('check.noName') }}</span><span class="line__meta whitespace-normal! wrap-anywhere">{{ sentence(d.why) }}</span></li></ul>
      </details>
      <ul v-if="seen.items.length" class="lines strial__list" tabindex="0" :aria-label="$t('check.good')"><li v-for="r in seen.items" :key="r.id" class="strial__row"><span class="strial__name">{{ r.title }}</span><span class="line__meta"><Dots :parts="[r.sizeBytes ? fmt.size(r.sizeBytes) : $t('source.noSize'), r.seeders != null && $t('n.seeders', r.seeders), fmt.ago(r.publishedAt)]" /></span></li></ul>
      <p class="field__hint wrap-anywhere">{{ $t('manual.asked', { list: seen.queries.map(x => `«${x}»`).join(', ') }) }}</p>
    </div>
  </div>
</template>

<style scoped>
.strial { display: grid; gap: 14px; margin-top: 16px; transition: opacity .15s; }
.strial > * { min-width: 0; margin: 0; }
.strial > .fold { margin: -8px 0; }
.strial.is-old { opacity: .5; }
.strial__list { margin: 0; padding: 0; list-style: none; max-height: 420px; overflow: auto; }
.fold .strial__list { margin-top: 6px; }
.strial__row { display: grid; gap: 3px; padding: 10px 0; }
.strial__row + .strial__row { border-top: 1px solid var(--hair); }
.strial__name { font-size: 14px; overflow-wrap: anywhere; }
.strial__url { font: 12.5px/1.5 var(--font-mono, monospace); color: var(--text-2); overflow-wrap: anywhere; }
.strial__url b { font-weight: 500; color: var(--text-3); }
</style>
