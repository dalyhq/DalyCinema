<script setup lang="ts">
import type { TorrentStatus } from '~/api/types'
import type { Player } from '~/composables/usePlayer'
import type { Upscale } from '~/composables/useUpscale'
import { api } from '~/api/client'
// «Статистика воспроизведения» поверх видео: что играет, кто пережимает и хватает ли сети
const props = defineProps<{ p: Player, up: Upscale }>()
defineEmits<{ close: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const now = shallowRef(props.p.stats())
/** Кадров на экране в секунду: раскодированные ещё не значит показанные */
const onScreen = ref<number | null>(null)
const torrent = shallowRef<TorrentStatus | null>(null)
let was: { shown: number | null, at: number } = { shown: null, at: 0 }
useIntervalFn(() => {
  const n = now.value = props.p.stats()
  const at = performance.now()
  onScreen.value = n?.shown != null && was.shown != null && n.shown >= was.shown && !props.p.paused.value ? Math.round((n.shown - was.shown) * 1000 / (at - was.at)) : null
  was = { shown: n?.shown ?? null, at }
}, 1000)
useIntervalFn(async () => { const s = props.p.session.value; if (s?.streaming) torrent.value = await api.get<TorrentStatus>(`/playback/${s.id}/torrent`).catch(() => null) }, 3000, { immediateCallback: true })
const mbit = (bps: number) => t('pstat.mbit', { n: (bps / 1e6).toLocaleString(fmt.locale.value, { maximumFractionDigits: 1 }) })
const rows = computed(() => {
  const s = props.p.session.value
  const n = now.value
  if (!s || !n) return []
  const v = s.version
  const a = props.p.audio.value
  const u = props.up.now.value
  const sub = props.p.subtitle.value
  const out: [string, string | null | undefined][] = [
    [t('pstat.way'), [t(`pstat.modes.${s.decision.video === 'transcode' ? 'transcode' : s.decision.audio === 'transcode' ? 'audio' : s.mode === 'hls' ? 'remux' : 'direct'}`), n.engine].join(' · ')],
    [t('pstat.why'), s.decision.reason],
    [t('pstat.file'), [v.label, v.container?.toUpperCase(), v.sizeBytes ? fmt.size(v.sizeBytes) : null, v.durationMs ? mbit(v.sizeBytes * 8000 / v.durationMs) : null].filter(Boolean).join(' · ')],
    [t('pstat.video'), [codecName(v.codec ?? ''), v.video?.profile, v.width && v.height ? `${v.width}×${v.height}` : null, v.video?.bitDepth ? t('pstat.bit', { n: v.video.bitDepth }) : null, v.hdr, v.video?.fps ? t('pstat.fps', { n: v.video.fps.toLocaleString(fmt.locale.value) }) : null].filter(Boolean).join(' · ')],
    [t('pstat.shown'), n.width ? `${n.width}×${n.height} → ${n.boxW}×${n.boxH}` : null],
    [t('player.up.title'), u && [`${NET_NAMES[u.net]}${u.clean && u.net !== 'light' ? ` · ${t('player.up.cleanShort')}` : ''}`, `${u.w}×${u.h} → ${u.outW}×${u.outH}`, t('pstat.ms', { n: u.ms.toLocaleString(fmt.locale.value, { maximumFractionDigits: 1 }) })].join(' · ')],
    [t('pstat.audio'), a && [codecName(a.codec), channelsName(a.channels), fmt.audioName(a)].join(' · ')],
    [t('pstat.subs'), sub && [fmt.subName(sub), sub.format.toUpperCase()].join(' · ')],
    [t('pstat.onScreen'), onScreen.value == null ? null : t('pstat.fps', { n: onScreen.value })],
    [t('pstat.dropped'), n.frames != null ? `${n.dropped} / ${n.frames}` : null],
    [t('pstat.ahead'), t('pstat.sec', { n: Math.round(n.aheadMs / 1000) })],
    [t('pstat.net'), n.bps ? mbit(n.bps) : null],
    [t('pstat.torrent'), torrent.value && [fmt.speed(torrent.value.downBps), t('n.peers', torrent.value.peers), `${fmt.size(torrent.value.doneBytes)} / ${fmt.size(torrent.value.sizeBytes)}`].join(' · ')],
    [t('player.speed'), props.p.rate.value === 1 ? null : `${props.p.rate.value.toLocaleString(fmt.locale.value)}×`],
  ]
  return out.filter((r): r is [string, string] => !!r[1])
})
</script>

<template>
  <section class="stats" :aria-label="$t('player.stats')">
    <button type="button" class="icon-btn icon-btn--sm stats__x" :aria-label="$t('act.close')" @click="$emit('close')"><Ic n="ph:x" /></button>
    <dl><template v-for="[k, v] in rows" :key="k"><dt>{{ k }}</dt><dd>{{ v }}</dd></template></dl>
  </section>
</template>
