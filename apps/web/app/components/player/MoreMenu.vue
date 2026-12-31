<script setup lang="ts">
import type { Marker, MarkerType, Quality } from '~/api/types'
import type { Player } from '~/composables/usePlayer'
import type { SleepTimer } from '~/composables/useSleep'
import type { Upscale } from '~/composables/useUpscale'
import { api } from '~/api/client'
// Шестерёнка: строка говорит, что выбрано сейчас, варианты — на шаг глубже. Админу — ещё сдвиг внешней озвучки и отметки
const props = defineProps<{ p: Player, up: Upscale, sleep: SleepTimer, queued: boolean, /** телефон стоя: клавиш там нет */ stacked?: boolean }>()
defineEmits<{ together: [], remote: [], keys: [] }>()
const fit = defineModel<Fit>('fit', { required: true })
const stats = defineModel<boolean>('stats', { required: true })
const queue = useQueue()
const problem = useProblem()
const markers = defineModel<Marker[]>('markers', { required: true })
const { t } = useI18n()
const auth = useAuth()
const ui = useUi()
const fmt = useFmt()
const s = computed(() => props.p.session.value!)
const repeats = computed(() => (props.queued ? ['off', 'all', 'one'] : ['off', 'one']) as Repeat[])
const opts = useTrackOptions()
type Row = { id: string, name: string, meta?: string[], on: boolean, pick: () => void }
type Page = 'quality' | 'up' | 'speed' | 'sleep' | 'fit' | 'repeat' | 'offset' | 'markers'
const page = ref<Page | null>(null)
/** Сами файлы и сжатие на сервере — один выбор: играет всегда что-то одно */
const files = computed<Row[]>(() => opts.versions(s.value.versions).map(v => ({ ...v, on: s.value.quality === 'original' && v.id === s.value.version.id, pick: () => pickFile(v.id) })))
const squeezed = computed<Row[]>(() => s.value.qualities.filter(q => q !== 'original').map(q => ({ id: q, name: `${q}p`, on: s.value.quality === q, pick: () => { if (q !== s.value.quality) props.p.reopen({ quality: q as Quality }) } })))
function pickFile(id: string) {
  const v = s.value.versions.find(x => x.id === id)
  if (!v) return
  if (v.id !== s.value.version.id) props.p.reopen({ versionId: v.id, quality: 'original', audioTrackId: matchAudio(v.audio, props.p.audio.value)?.id, subtitleTrackId: matchSubtitle(v.subtitles, props.p.subtitle.value)?.id ?? null })
  else if (s.value.quality !== 'original') props.p.reopen({ quality: 'original' })
}
const speed = (r: number) => (r === 1 ? t('player.normal') : `${r.toLocaleString(fmt.locale.value)}×`)
const sleeps = computed(() => (['off', ...SLEEP_MIN, ...(s.value.episode ? ['end' as const] : [])] as const))
const sleepName = (m: 'off' | 'end' | number) => (typeof m === 'number' ? t('fmt.m', { m }) : t(m === 'off' ? 'sleep.off' : 'sleep.end'))
const rowsOf = computed<Row[]>(() => ({
  quality: files.value,
  speed: SPEEDS.map(r => ({ id: `${r}`, name: speed(r), on: props.p.rate.value === r, pick: () => props.p.setRate(r) })),
  sleep: sleeps.value.map(m => ({ id: `${m}`, name: sleepName(m), on: props.sleep.mode.value === m, pick: () => props.sleep.set(m) })),
  up: UPSCALES.map(m => ({ id: m, name: t(`player.up.modes.${m}`), meta: props.up.mode.value === m && props.up.now.value ? [NET_NAMES[props.up.now.value.net]] : m === 'off' || m === 'auto' ? [] : [NET_NAMES[m]], on: props.up.mode.value === m, pick: () => props.up.set({ mode: m }) })),
  fit: FITS.map(f => ({ id: f, name: t(`player.fits.${f}`), on: fit.value === f, pick: () => { fit.value = f } })),
  repeat: repeats.value.map(r => ({ id: r, name: t(`que.repeats.${r}`), on: queue.repeat === r, pick: () => { queue.repeat = r } })),
  offset: [], markers: [],
})[page.value ?? 'markers'])
const names = computed<Record<Page, string>>(() => ({ quality: t('player.quality'), up: t('player.up.title'), speed: t('player.speed'), sleep: t('sleep.title'), fit: t('player.fit'), repeat: t('que.repeat'), offset: t('player.offset'), markers: t('player.markers') }))
const lines = computed(() => [
  ...(files.value.length + squeezed.value.length > 1 ? [{ id: 'quality' as const, value: [...files.value, ...squeezed.value].find(x => x.on)?.name }] : []),
  ...(props.up.fits.value ? [{ id: 'up' as const, value: t(`player.up.modes.${props.up.mode.value}`) }] : []),
  { id: 'speed' as const, value: speed(props.p.rate.value) },
  ...(props.p.lead.value ? [] : [{ id: 'sleep' as const, value: props.sleep.left.value != null ? clock(props.sleep.left.value) : sleepName(props.sleep.mode.value) }]),
  { id: 'fit' as const, value: t(`player.fits.${fit.value}`) },
  ...(props.p.lead.value ? [] : [{ id: 'repeat' as const, value: t(`que.repeats.${queue.repeat}`) }]),
  ...(auth.isAdmin && !s.value.extra ? [...(props.p.audio.value?.external ? [{ id: 'offset' as const, value: '' }] : []), { id: 'markers' as const, value: '' }] : []),
])

const offset = ref(0)
watch(props.p.audio, (a) => { offset.value = a?.offsetMs ?? 0 }, { immediate: true })
const busy = ref(false)
async function run(fn: () => Promise<unknown>) {
  busy.value = true
  try { await fn() }
  catch (e) { ui.toast(fmt.error(e)) }
  busy.value = false
}
const saveOffset = () => run(async () => {
  await api.put(`/versions/${s.value.version.id}/audio-offset`, { audioTrackId: props.p.audioId.value, offsetMs: offset.value })
  await props.p.reopen()
  ui.toast(t('player.offsetSaved'))
})

const TYPES: MarkerType[] = ['recap', 'opening', 'ending', 'preview', 'credits']
const rows = ref<{ type: MarkerType, start: string, end: string, was?: Marker }[]>([])
watch(markers, (m) => { rows.value = m.map(x => ({ type: x.type, start: clock(x.startMs), end: clock(x.endMs), was: x })) }, { immediate: true })
// В поле целые секунды: нетронутое время сохраняем с прежней точностью
const exact = (text: string, was?: number) => (was != null && clock(was) === text ? was : parseClock(text))
const parsed = computed(() => rows.value.map(r => ({ type: r.type, startMs: exact(r.start, r.was?.startMs), endMs: exact(r.end, r.was?.endMs) })))
const invalid = computed(() => parsed.value.map(r => r.startMs == null || r.endMs == null || r.endMs <= r.startMs))
const saveMarkers = () => run(async () => {
  markers.value = await api.put<Marker[]>(`/versions/${s.value.version.id}/markers`, { markers: parsed.value })
  ui.toast(t('player.markersSaved'))
})
</script>

<template>
  <div class="pset" :class="{ 'pset--wide': page === 'markers' }">
    <template v-if="!page">
      <button v-for="l in lines" :key="l.id" type="button" class="pset__row" @click="page = l.id"><span>{{ names[l.id] }}</span><span class="pset__value">{{ l.value }}</span><Ic n="ph:caret-right" class="pset__go" /></button>
      <div class="pset__row"><span>{{ $t('player.stats') }}</span><Toggle v-model="stats" class="ml-auto" :label="$t('player.stats')" /></div>
      <hr class="pset__line">
      <button v-if="!p.lead.value && !s.extra" type="button" class="pset__row" @click="$emit('together')">{{ $t('room.act') }}</button>
      <button v-if="!s.extra" type="button" class="pset__row" @click="$emit('remote')">{{ $t('remote.on') }}</button>
      <button v-if="!stacked" type="button" class="pset__row only-desktop" @click="$emit('keys')">{{ $t('player.keys') }}</button>
      <button v-if="problem.can" type="button" class="pset__row" @click="problem.open = true">{{ $t('problem.act') }}</button>
    </template>
    <template v-else>
      <button type="button" class="pset__row pset__back" :aria-label="$t('act.back')" @click="page = null"><Ic n="ph:caret-left" /><span>{{ names[page] }}</span></button>
      <p v-if="page === 'speed' && p.lead.value" class="pset__note">{{ $t('room.rateNote') }}</p>
      <p v-if="page === 'up'" class="pset__note">{{ up.why.value ? $t(up.why.value === 'weak' ? 'player.up.gaveUp' : `player.up.why.${up.why.value}`) : $t('player.up.note') }}</p>
      <div v-if="rowsOf.length" role="radiogroup" :aria-label="names[page]">
        <template v-for="(x, i) in page === 'quality' ? [...rowsOf, ...squeezed] : rowsOf" :key="x.id">
          <p v-if="page === 'quality' && i === rowsOf.length" class="pset__note">{{ $t('player.weak') }}</p>
          <button type="button" role="radio" class="pset__row" :class="{ 'is-on': x.on }" :aria-checked="x.on" @click="x.pick"><Ic n="ph:check" class="pset__check" /><span>{{ x.name }}</span><span v-if="x.meta?.length" class="pset__value"><Dots :parts="x.meta" /></span></button>
        </template>
      </div>
      <div v-if="page === 'up' && up.mode.value !== 'off' && up.mode.value !== 'light'" class="pset__row pset__row--two"><span>{{ $t('player.up.clean') }}<small>{{ $t('player.up.cleanNote') }}</small></span><Toggle :model-value="up.clean.value" class="ml-auto" :label="$t('player.up.clean')" @update:model-value="up.set({ clean: !!$event })" /></div>
      <div v-else-if="page === 'offset' && p.audio.value?.external" class="pset__form">
        <OffsetField v-model="offset" :label="$t('player.offset')"><button type="button" class="btn btn--ghost btn--sm ml-2" :disabled="busy || offset === p.audio.value.offsetMs" @click="saveOffset">{{ $t('act.apply') }}</button></OffsetField>
        <p class="field__hint">{{ $t('player.offsetNote', { name: fmt.audioName(p.audio.value) }) }}</p>
      </div>
      <div v-else-if="page === 'markers'" class="pset__form">
        <div v-for="(r, i) in rows" :key="i" class="mkrow">
          <Pick v-model="r.type" :label="$t('player.markers')" :options="TYPES.map(x => ({ value: x, label: $t(`marker.${x}`) }))" />
          <span v-for="k in (['start', 'end'] as const)" :key="k" class="mkrow__t"><input v-model="r[k]" class="input input--sm" :aria-label="$t(`player.${k}`)" :aria-invalid="invalid[i]"><button type="button" class="icon-btn icon-btn--sm" :aria-label="$t('player.now')" :title="$t('player.now')" @click="r[k] = clock(p.time.value)"><Ic n="ph:crosshair-simple" /></button></span>
          <button type="button" class="icon-btn icon-btn--sm" :aria-label="$t('act.delete')" @click="rows.splice(i, 1)"><Ic n="ph:trash" /></button>
        </div>
        <p class="field__hint">{{ $t('player.markersNote') }}</p>
        <div class="form__actions"><button type="button" class="btn btn--text" @click="rows.push({ type: 'opening', start: clock(p.time.value), end: clock(p.time.value + 90000) })"><Ic n="ph:plus" />{{ $t('player.markerAdd') }}</button><button type="button" class="btn btn--ghost btn--sm" :disabled="busy || invalid.some(Boolean)" @click="saveMarkers">{{ $t('act.save') }}</button></div>
      </div>
    </template>
  </div>
</template>
