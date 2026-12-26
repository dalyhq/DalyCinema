<script setup lang="ts">
import type { FlowDetails, FlowLine } from '~/api/types'
import { api } from '~/api/client'
// Один просмотр по отрезкам в десять секунд. Самое свежее — сверху
const route = useRoute()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { data, error, reload } = useLoad(s => api.get<FlowDetails>(`/admin/flow/${route.params.id}`, undefined, s))
const visible = useDocumentVisibility()
useIntervalFn(() => { if (visible.value === 'visible' && data.value && Date.now() - Date.parse(data.value.flow.lastAt) < 60_000) reload() }, 10_000)
const all = ref(false)
const lines = computed(() => { const l = data.value?.lines ?? []; return all.value ? l : l.slice(0, 120) })
const num = (n: number | null | undefined, digits = 0) => (n == null ? '—' : n.toLocaleString(fmt.locale.value, { maximumFractionDigits: digits }))
const sec = (ms: number | null | undefined) => (ms == null ? '—' : t('pstat.sec', { n: num(ms / 1000, 1) }))
const facts = computed(() => {
  const f = data.value?.flow
  if (!f) return []
  const w = f.way
  const a = f.about ?? {}
  return ([
    [t('flow.device'), [f.device ?? f.platform, a.screen].filter(Boolean).join(' · ')],
    [t('flow.gpu'), [a.gpu, a.hardware === true ? t('flow.hardware') : a.hardware === false ? t('flow.software') : null].filter(Boolean).join(' · ')],
    [t('pstat.video'), [`${w.width}×${w.height}${w.toHeight ? ` → ${w.toHeight}p` : ''}`, w.fps && t('pstat.fps', { n: num(w.fps, 2) }), w.bitrate && t('pstat.mbit', { n: num(w.bitrate / 1e6, 1) }), w.hdr].filter(Boolean).join(' · ')],
    [t('pstat.way'), [t(`pstat.modes.${w.video === 'transcode' ? 'transcode' : w.audio === 'transcode' ? 'audio' : w.video === 'copy' ? 'remux' : 'direct'}`), w.torrent && t('flow.fromTorrent')].filter(Boolean).join(' · ')],
    [t('pstat.why'), w.why],
  ] as [string, string | null | undefined][]).filter((r): r is [string, string] => !!r[1])
})
const said = (l: FlowLine) => (l.note === 'closed' ? t('flow.closed') : t(`flow.${l.note}`, { part: l.part ?? '', s: num((l.ms ?? 0) / 1000, 1), text: l.text ?? '' }))
async function copy() {
  try { await navigator.clipboard.writeText(flowText(data.value!)); ui.toast(t('srv.copied')) }
  catch { ui.toast(t('srv.copyFailed')) }
}
</script>

<template>
  <div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <div class="page__head"><h1 class="page__title">{{ data.flow.title ?? $t('flow.one') }}<template v-if="data.flow.episode"> · {{ data.flow.episode }}</template></h1><div class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="copy"><Ic n="ph:copy" /><span>{{ $t('flow.copy') }}</span></button></div></div>
      <p class="sect__lead"><span class="flowname">{{ data.flow.title ?? $t('flow.one') }} · </span><NuxtLink :to="`/admin/people/${data.flow.userId}`">{{ data.flow.userName }}</NuxtLink> · <FlowVerdict :f="data.flow" /></p>
      <dl class="flowfacts"><template v-for="[k, v] in facts" :key="k"><dt>{{ k }}</dt><dd>{{ v }}</dd></template></dl>
      <div class="flowtable"><table class="table">
        <thead><tr><th>{{ $t('flow.at') }}</th><th>{{ $t('flow.result') }}</th><th>{{ $t('flow.frames') }}</th><th>{{ $t('flow.ahead') }}</th><th>{{ $t('flow.wait') }}</th><th>{{ $t('flow.net') }}</th><th>{{ $t('flow.server') }}</th><th v-if="data.flow.way.torrent">{{ $t('flow.torrent') }}</th></tr></thead>
        <tbody>
          <tr v-for="(l, i) in lines" :key="i" :class="{ 'is-bad': l.trouble || l.note === 'failedPart' }">
            <td><time :datetime="l.at">{{ timeOf(l.at, fmt.locale.value) }}</time><small>{{ clock(l.positionMs) }}</small></td>
            <td v-if="l.note" class="flowtable__why" :colspan="data.flow.way.torrent ? 7 : 6">{{ said(l) }}</td>
            <template v-else-if="l.health">
              <td class="flowtable__why">{{ l.trouble ? $t(`flow.why.${l.trouble}`) : l.health.hidden ? $t('flow.hidden') : l.health.playedMs < 4000 ? $t('ovw.paused') : $t('flow.fine') }}<small v-if="l.health.error">{{ l.health.error }}</small></td>
              <td>{{ l.health.playedMs < 1000 || (l.health.shown == null && l.health.frames == null) ? '—' : $t('flow.ofFrames', { a: num(perSec(l.health.shown, l.health.playedMs)), b: num(perSec(l.health.frames, l.health.playedMs)) }) }}<small v-if="l.health.dropped">{{ $t('flow.dropped', { n: num(l.health.dropped) }) }}</small></td>
              <td>{{ sec(l.health.aheadMs) }}</td>
              <td>{{ l.health.stalls ? sec(l.health.stallMs) : '—' }}<small v-if="l.health.seeks">{{ $t('flow.seeks', { n: l.health.seeks }) }}</small></td>
              <td>{{ l.health.netBps ? $t('pstat.mbit', { n: num(l.health.netBps / 1e6) }) : '—' }}</td>
              <td>{{ l.served?.parts ? sec(l.served.waitMs) : '—' }}</td>
              <td v-if="data.flow.way.torrent">{{ l.torrent ? fmt.speed(l.torrent.downBps) : '—' }}<small v-if="l.torrent">{{ $t('n.peers', l.torrent.peers) }}</small></td>
            </template>
          </tr>
        </tbody>
      </table></div>
      <button v-if="!all && data.lines.length > 120" type="button" class="btn btn--ghost mt-5" @click="all = true">{{ $t('srv.older') }}</button>
    </template>
  </div>
</template>
