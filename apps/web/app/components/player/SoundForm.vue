<script setup lang="ts">
import type { Sticker } from '~/api/types'
// Звук: какие шесть секунд взять и какой у него значок. Подвинул — сразу услышал
const props = defineProps<{ what: { to: Sticker | null, file: File | null, sound: AudioBuffer | null }, many: number, busy: boolean }>()
const emit = defineEmits<{ save: [o: { from: number, name: string, icon: string, color: string }], cancel: [] }>()
const { to, file, sound } = props.what
const bare = !to || !!to.bare
const name = ref(to?.name ?? file?.name.replace(/\.[^.]+$/, '').slice(0, 40) ?? '')
const icon = ref(to?.soundIcon ?? SOUND_ICONS[0] as string)
// Цвет по кругу: подряд добавленные звуки сразу различаются
const color = ref(to?.soundColor ?? SOUND_COLORS[(props.many * 3 + 5) % SOUND_COLORS.length] as string)

const long = sound?.duration ?? 0
/** Короткий берём целиком, выбирать в нём нечего */
const cuts = long > SOUND_SECS + 0.2
const data = sound?.getChannelData(0)
const bars = cuts ? loudness(data!, 72) : []
const from = ref(cuts ? firstSound(data!, sound!.sampleRate) : 0)
const wave = useTemplateRef<HTMLElement>('wave')
const place = (e: PointerEvent) => { const r = wave.value!.getBoundingClientRect(); from.value = cutFrom((e.clientX - r.left) / r.width * long - SOUND_SECS / 2, long) }
const taken = (i: number) => { const at = (i + 0.5) / bars.length * long; return at >= from.value && at <= from.value + SOUND_SECS }

let ctx: AudioContext | null = null
const src = shallowRef<AudioBufferSourceNode | null>(null)
function hush() { src.value?.stop(); src.value = null }
function hear() {
  hush()
  if (!sound) return
  ctx ??= new AudioContext()
  ctx.resume().catch(() => {})
  const s = new AudioBufferSourceNode(ctx, { buffer: sound })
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
  <form class="cut" @submit.prevent="emit('save', { from, name, icon, color })">
    <div v-if="cuts" class="cut__line">
      <p class="cut__say"><span>{{ $t('stick.cut') }}</span><b>{{ span }}</b></p>
      <div ref="wave" class="cut__wave" role="slider" tabindex="0" :aria-label="$t('stick.cut')" aria-valuemin="0" :aria-valuemax="Math.round(long - SOUND_SECS)" :aria-valuenow="Math.round(from)" :aria-valuetext="span" @pointerdown="hold" @pointermove="held && place($event)" @pointerup="free" @pointercancel="held = false" @keydown="keys">
        <span class="cut__in" :style="{ left: `${from / long * 100}%`, width: `${SOUND_SECS / long * 100}%` }" /><i v-for="(b, i) in bars" :key="i" :class="{ 'is-in': taken(i) }" :style="{ height: `${Math.max(4, b * 100)}%` }" />
      </div>
    </div>
    <div class="cut__line cut__look">
      <SoundIcon class="cut__face" :icon="icon" :color="color" />
      <input v-if="bare" v-model="name" class="input input--sm cut__name" type="text" maxlength="40" autocomplete="off" :placeholder="$t('stick.name')" :aria-label="$t('stick.name')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
      <div class="cut__colors" role="radiogroup" :aria-label="$t('stick.color')"><button v-for="c in SOUND_COLORS" :key="c" type="button" role="radio" class="cut__color" :aria-checked="color === c" :aria-label="$t(`stick.colors.${c}`)" :title="$t(`stick.colors.${c}`)" @click="color = c"><span class="snd" :data-color="c" /></button></div>
      <ScrollLine class="cut__icons" role="radiogroup" :aria-label="$t('stick.icon')"><button v-for="i in SOUND_ICONS" :key="i" type="button" role="radio" class="cut__icon" :aria-checked="icon === i" @click="icon = i">{{ i }}</button></ScrollLine>
      <div class="cut__acts">
        <button v-if="sound" type="button" class="btn btn--text" @click="src ? hush() : hear()"><Ic :n="src ? 'ph:stop-fill' : 'ph:play-fill'" /><span>{{ $t(src ? 'stick.stop' : 'stick.hear') }}</span></button>
        <button type="button" class="btn btn--text" @click="emit('cancel')">{{ $t('act.cancel') }}</button>
        <button type="submit" class="btn btn--play btn--sm" :disabled="busy">{{ $t('act.save') }}</button>
      </div>
    </div>
  </form>
</template>
