<script setup lang="ts">
import type { DeviceCommand, PlayerDevice } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// «Играть на…» и пульт: свои устройства, на которых сейчас открыт кинотеатр
const props = defineProps<{ what?: { titleId: string, episodeId?: string | null, positionMs?: number, title: string } | null }>()
const emit = defineEmits<{ sent: [] }>()
const { t } = useI18n()
const ui = useUi()
const { busy, act } = useAct()
const { data, error, reload } = useLoad(async () => {
  try { return (await api.get<PlayerDevice[]>('/devices/players')).filter(d => !d.current) }
  catch (e) { if (e instanceof ApiFailure && e.status === 404) return []; throw e }
})
useIntervalFn(reload, 5000)
/** Между ответами сервера время идёт само */
const now = ref(Date.now())
useIntervalFn(() => { now.value = Date.now() }, 1000)
const at = ref(Date.now())
watch(data, () => { at.value = Date.now() })
const place = (d: PlayerDevice) => (d.playing ? Math.min(d.playing.durationMs, d.playing.positionMs + (d.playing.paused ? 0 : Math.max(0, now.value - at.value))) : 0)
const say = (d: PlayerDevice, c: DeviceCommand) => act(async () => { await api.post(`/devices/${d.id}/command`, c); await reload() })
async function send(d: PlayerDevice) {
  const w = props.what!
  if (await say(d, { type: 'play', titleId: w.titleId, episodeId: w.episodeId, positionMs: w.positionMs == null ? undefined : Math.round(w.positionMs) })) { ui.toast(t('remote.sent', { name: d.name })); emit('sent') }
}
</script>

<template>
  <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="!data" class="grid gap-3"><div v-for="n in 2" :key="n" class="sk h-16" /></div>
  <template v-else>
    <div v-if="data.length" class="lines">
      <div v-for="d in data" :key="d.id" class="remote">
        <div class="line border-0!"><Ic :n="deviceIcon(d.platform)" class="line__ic" /><span class="line__main"><span class="line__name">{{ d.name }}</span><span class="line__meta">{{ d.playing ? $t(d.playing.paused ? 'remote.paused' : 'remote.playing', { title: d.playing.title }) : $t('remote.idle') }}</span></span><button v-if="what" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="send(d)">{{ $t('remote.here') }}</button></div>
        <div v-if="d.playing" class="remote__ctl">
          <button type="button" class="icon-btn" :aria-label="$t('player.backN', { n: 10 })" :disabled="busy" @click="say(d, { type: 'seek', positionMs: Math.max(0, place(d) - 10000) })"><Ic n="ph:arrow-counter-clockwise" /></button>
          <button type="button" class="icon-btn" :aria-label="$t(d.playing.paused ? 'act.watch' : 'player.pause')" :disabled="busy" @click="say(d, { type: d.playing.paused ? 'play' : 'pause' })"><Ic :n="d.playing.paused ? 'ph:play-fill' : 'ph:pause-fill'" /></button>
          <button type="button" class="icon-btn" :aria-label="$t('player.fwdN', { n: 10 })" :disabled="busy" @click="say(d, { type: 'seek', positionMs: place(d) + 10000 })"><Ic n="ph:arrow-clockwise" /></button>
          <input class="range" type="range" min="0" :max="d.playing.durationMs" :value="place(d)" :aria-label="$t('player.position')" @keydown.stop @change="say(d, { type: 'seek', positionMs: Number(($event.target as HTMLInputElement).value) })">
          <span class="line__meta">{{ clock(place(d)) }}</span>
          <button type="button" class="icon-btn" :aria-label="$t('remote.stop')" :disabled="busy" @click="say(d, { type: 'stop' })"><Ic n="ph:stop-fill" /></button>
        </div>
      </div>
    </div>
    <p v-else class="field__hint">{{ $t('remote.note') }}</p>
  </template>
</template>
