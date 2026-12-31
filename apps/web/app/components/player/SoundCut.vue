<script setup lang="ts">
// Какие шесть секунд взять из длинного звука: подвинул — сразу услышал
const props = defineProps<{ sound: AudioBuffer, busy: boolean }>()
const emit = defineEmits<{ pick: [from: number], cancel: [] }>()
const long = props.sound.duration
const data = props.sound.getChannelData(0)
const bars = loudness(data, 72)
const from = ref(firstSound(data, props.sound.sampleRate))
const wave = useTemplateRef<HTMLElement>('wave')
const place = (e: PointerEvent) => { const r = wave.value!.getBoundingClientRect(); from.value = cutFrom((e.clientX - r.left) / r.width * long - SOUND_SECS / 2, long) }
const taken = (i: number) => { const at = (i + 0.5) / bars.length * long; return at >= from.value && at <= from.value + SOUND_SECS }

let ctx: AudioContext | null = null
const src = shallowRef<AudioBufferSourceNode | null>(null)
function hush() { src.value?.stop(); src.value = null }
function hear() {
  hush()
  ctx ??= new AudioContext()
  ctx.resume().catch(() => {})
  const s = new AudioBufferSourceNode(ctx, { buffer: props.sound })
  s.connect(ctx.destination)
  s.onended = () => { if (src.value === s) src.value = null }
  s.start(0, from.value, SOUND_SECS)
  src.value = s
}
const held = ref(false)
function hold(e: PointerEvent) { held.value = true; hush(); (e.currentTarget as Element).setPointerCapture(e.pointerId); place(e) }
function free() { if (held.value) { held.value = false; hear() } }
function keys(e: KeyboardEvent) {
  const by = { ArrowLeft: -0.25, ArrowDown: -0.25, ArrowRight: 0.25, ArrowUp: 0.25, PageDown: -SOUND_SECS, PageUp: SOUND_SECS, Home: -long, End: long }[e.key]
  if (by == null) return
  e.preventDefault(); e.stopPropagation()
  hush()
  from.value = cutFrom(from.value + by, long)
}
onBeforeUnmount(() => { hush(); ctx?.close().catch(() => {}) })
const span = computed(() => `${clock(from.value * 1000)} – ${clock((from.value + SOUND_SECS) * 1000)}`)
</script>

<template>
  <div class="cut">
    <p class="cut__say"><span>{{ $t('stick.cut') }}</span><b>{{ span }}</b></p>
    <div ref="wave" class="cut__wave" role="slider" tabindex="0" :aria-label="$t('stick.cut')" aria-valuemin="0" :aria-valuemax="Math.round(long - SOUND_SECS)" :aria-valuenow="Math.round(from)" :aria-valuetext="span" @pointerdown="hold" @pointermove="held && place($event)" @pointerup="free" @pointercancel="held = false" @keydown="keys">
      <span class="cut__in" :style="{ left: `${from / long * 100}%`, width: `${SOUND_SECS / long * 100}%` }" /><i v-for="(b, i) in bars" :key="i" :class="{ 'is-in': taken(i) }" :style="{ height: `${Math.max(4, b * 100)}%` }" />
    </div>
    <div class="cut__acts">
      <button type="button" class="btn btn--text" @click="src ? hush() : hear()"><Ic :n="src ? 'ph:stop-fill' : 'ph:play-fill'" /><span>{{ $t(src ? 'stick.stop' : 'stick.hear') }}</span></button>
      <button type="button" class="btn btn--text" @click="emit('cancel')">{{ $t('act.cancel') }}</button>
      <button type="button" class="btn btn--play btn--sm" :disabled="busy" @click="emit('pick', from)">{{ $t('act.save') }}</button>
    </div>
  </div>
</template>
