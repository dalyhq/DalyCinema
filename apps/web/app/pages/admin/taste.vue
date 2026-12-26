<script setup lang="ts">
import type { AdminTaste } from '~/api/types'
import { api } from '~/api/client'
// Рекомендации: модель смысла, сеть вкуса и то, помогают ли советы. Без первых двух всё работает на правилах
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<AdminTaste>('/admin/taste'))
const { old } = useOldServer(error)
const visible = useDocumentVisibility()
const working = computed(() => ['downloading', 'indexing'].includes(data.value?.meaning.state ?? '') || data.value?.network.state === 'learning')
useIntervalFn(() => { if (working.value && visible.value === 'visible') reload() }, 2000)
const { busy, act } = useAct()
const n = (x: number) => x.toLocaleString(fmt.locale.value)
const pct = (x: number, digits = 0) => t('taste.pct', { n: (x * 100).toLocaleString(fmt.locale.value, { maximumFractionDigits: digits }) })

// ─── Модель смысла ───
const m = computed(() => data.value!.meaning)
const turnOn = () => act(async () => { await api.post('/admin/taste/model'); await reload() })
const removing = ref(false)
const turnOff = () => act(async () => { await api.del('/admin/taste/model'); removing.value = false; await reload() }, t('adv.off'))
const stop = () => act(async () => { await api.del('/admin/taste/model'); await reload() })
const mIcon = computed(() => ({ off: 'ph:download-simple', downloading: 'ph:circle-notch', indexing: 'ph:circle-notch', ready: 'ph:check-circle', error: 'ph:warning-circle' })[m.value.state])
const mText = computed(() => (m.value.state === 'downloading'
  ? t('adv.got', { a: fmt.size((m.value.progress ?? 0) * m.value.sizeBytes), b: fmt.size(m.value.sizeBytes) })
  : t('adv.read', { a: n(m.value.titles), b: n(m.value.total) })))
/** Ссылкой — только обычный адрес */
const origin = computed(() => (/^https:\/\//.test(m.value.source) ? { href: m.value.source, name: m.value.source.replace(/^https:\/\/(www\.)?/, '').replace(/\/$/, '') } : { href: null, name: m.value.source }))

// ─── Сеть вкуса ───
const net = computed(() => data.value!.network)
const train = () => act(async () => { await api.post('/admin/taste/train'); await reload() }, t('adv.training'))
const nIcon = computed(() => ({ off: 'ph:hourglass-medium', learning: 'ph:circle-notch', rules: 'ph:equals', on: 'ph:check-circle' })[net.value.state])
const versions = computed(() => [...net.value.versions].sort((a, b) => b.version - a.version))
const allVersions = ref(false)

// ─── Качество ───
const weeks = computed(() => data.value!.quality)
/** «16–22 дек.»: свой вид дат из настроек сюда не подходит, столбец узкий */
const range = computed(() => new Intl.DateTimeFormat(fmt.locale.value, { day: 'numeric', month: 'short' }))
const weekName = (iso: string) => { const a = new Date(`${iso.slice(0, 10)}T12:00:00`); const b = new Date(a); b.setDate(a.getDate() + 6); return range.value.formatRange(a, b) }
const part = (a: number, b: number) => (b ? a / b : 0)
const total = computed(() => weeks.value.reduce((s, w) => s + w.shown, 0))
const points = computed(() => weeks.value.map((w, i, all) => ({ key: w.week, name: weekName(w.week), tick: i % 2 === (all.length - 1) % 2 ? fmt.date(`${w.week.slice(0, 10)}T12:00:00`, { day: 'numeric', month: 'short' }) : '', value: part(w.opened, w.shown) * 100, text: w.shown ? pct(part(w.opened, w.shown), 1) : t('adv.noShown') })))
</script>

<template>
  <div class="adv">
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.advice') }}</h1></div>
    <StateBlock v-if="old" icon="ph:thumbs-up" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data" class="grid gap-3" aria-busy="true"><div class="sk h-40" /><div class="sk h-40" /></div>
    <template v-else>
      <p class="sect__lead">{{ $t('adv.lead') }}</p>
      <section id="meaning" class="sect"><h2 class="sect__title">{{ $t('adv.meaning') }}</h2><p class="sect__lead">{{ $t('adv.meaningNote') }}</p>
        <div class="keep"><Ic class="keep__ic" :class="{ 'spin': mIcon === 'ph:circle-notch', 'text-danger!': m.state === 'error' }" :n="mIcon" /><div class="keep__main flex-1" role="status"><b>{{ $t(`adv.model.${m.state}`) }}</b>
          <span v-if="m.state === 'error' && m.error" class="text-danger wrap-anywhere">{{ sentence(m.error) }}</span>
          <template v-if="m.state === 'downloading' || m.state === 'indexing'"><ProgressLine class="adv__bar" :value="m.progress ?? 0" :label="$t(`adv.model.${m.state}`)" /><span class="line__meta">{{ mText }}</span></template>
          <span v-else-if="m.state === 'ready'" class="line__meta">{{ mText }}</span></div></div>
        <dl class="tally max-w-[560px]"><div><dt>{{ $t('adv.name') }}</dt><dd>{{ m.model }}</dd></div><div><dt>{{ $t(m.state === 'ready' || m.state === 'indexing' ? 'adv.takes' : 'adv.size') }}</dt><dd>{{ fmt.size(m.sizeBytes) }}</dd></div><div><dt>{{ $t('adv.license') }}</dt><dd>{{ m.license }}</dd></div><div><dt>{{ $t('adv.source') }}</dt><dd class="min-w-0"><a v-if="origin.href" class="quiet wrap-anywhere" :href="origin.href" target="_blank" rel="noopener noreferrer">{{ origin.name }}</a><template v-else>{{ origin.name }}</template></dd></div></dl>
        <div class="form__actions mt-5">
          <button v-if="m.state === 'off' || m.state === 'error'" type="button" class="btn" :class="m.state === 'off' ? 'btn--play' : 'btn--ghost'" :disabled="busy" @click="turnOn"><span>{{ m.state === 'off' ? $t('adv.on', { size: fmt.size(m.sizeBytes) }) : $t('act.retry') }}</span></button>
          <button v-else-if="m.state === 'downloading'" type="button" class="btn btn--ghost" :disabled="busy" @click="stop"><span>{{ $t('adv.stop') }}</span></button>
          <button v-else type="button" class="btn btn--danger" :disabled="busy" @click="removing = true"><span>{{ $t('adv.remove') }}</span></button>
        </div></section>

      <section id="network" class="sect"><h2 class="sect__title">{{ $t('adv.network') }}</h2><p class="sect__lead">{{ $t('adv.networkNote') }}</p>
        <div class="keep"><Ic class="keep__ic" :class="{ spin: net.state === 'learning' }" :n="nIcon" /><div class="keep__main flex-1" role="status"><b>{{ $t(`adv.net.${net.state}`) }}</b><span v-if="net.note" class="line__meta">{{ net.note }}</span>
          <template v-if="net.rows < net.needed"><ProgressLine class="adv__bar" :value="part(net.rows, net.needed)" :label="$t('adv.rows')" /><span class="line__meta">{{ $t('adv.rowsOf', { a: n(net.rows), b: n(net.needed) }) }}</span></template><span v-else class="line__meta">{{ $t('adv.rowsAll', { n: n(net.rows) }) }}</span></div></div>
        <div class="form__actions"><button type="button" class="btn btn--ghost" :disabled="busy || net.state === 'learning' || net.rows < net.needed" @click="train"><span>{{ $t('adv.train') }}</span></button><span class="field__hint">{{ $t('adv.trainNote') }}</span></div>
        <template v-if="versions.length"><h3 class="adv__sub">{{ $t('adv.versions') }}</h3><p class="field__hint mb-2 max-w-[64ch]">{{ $t('adv.versionsNote') }}</p>
          <ul class="lines"><li v-for="v in allVersions ? versions : versions.slice(0, 5)" :key="v.version" class="line ver"><span class="ver__who"><span class="line__name">{{ $t('adv.version', { n: v.version }) }}<span v-if="v.active" class="ver__on">{{ $t('adv.active') }}</span></span><span class="line__meta"><Dots :parts="[fmt.ago(v.trainedAt), $t('adv.rowsN', { n: n(v.rows) }), v.personal && $t('adv.personal')]" /></span><span v-if="v.note" class="line__meta whitespace-normal!">{{ v.note }}</span></span>
            <span class="ver__cmp"><span class="ver__row"><span>{{ $t('adv.byNet') }}</span><span class="hbar__t" aria-hidden="true"><i :class="{ 'bg-fg!': v.network > v.rules }" :style="{ width: `${v.network * 100}%` }" /></span><b>{{ pct(v.network, 1) }}</b></span><span class="ver__row"><span>{{ $t('adv.byRules') }}</span><span class="hbar__t" aria-hidden="true"><i :style="{ width: `${v.rules * 100}%` }" /></span><b>{{ pct(v.rules, 1) }}</b></span></span>
            <span class="line__meta ver__sure">{{ $t('adv.sure', { n: pct(v.confidence) }) }}</span></li></ul>
          <button v-if="versions.length > 5" type="button" class="btn btn--text -ml-2.5" :aria-expanded="allVersions" @click="allVersions = !allVersions">{{ $t(allVersions ? 'act.collapse' : 'taste.all', { n: versions.length }) }}</button></template></section>

      <section id="quality" class="sect"><h2 class="sect__title">{{ $t('adv.quality') }}</h2><p class="sect__lead">{{ $t(total ? 'adv.qualityNote' : 'adv.qualityNone') }}</p>
        <template v-if="total"><BarChart class="mt-10" :label="$t('adv.opened')" :points="points" :height="112" />
          <div class="tablewrap mt-6"><table class="table adv__table"><thead><tr><th>{{ $t('adv.week') }}</th><th>{{ $t('adv.shown') }}</th><th>{{ $t('adv.openedN') }}</th><th>{{ $t('adv.watched') }}</th><th>{{ $t('adv.hidden') }}</th></tr></thead><tbody><tr v-for="w in [...weeks].reverse()" :key="w.week"><td>{{ weekName(w.week) }}</td><td>{{ n(w.shown) }}</td><td>{{ n(w.opened) }}</td><td>{{ n(w.watched) }}</td><td>{{ n(w.hidden) }}</td></tr></tbody></table></div></template></section>
      <Confirm v-model:open="removing" :title="$t('adv.removeQ')" :text="$t('adv.removeText', { size: fmt.size(m.sizeBytes) })" :action="$t('adv.removeDo')" :busy="busy" @confirm="turnOff" />
    </template>
  </div>
</template>
