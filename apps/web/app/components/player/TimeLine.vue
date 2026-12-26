<script setup lang="ts">
import type { Chapter, Marker, PlaybackSession } from '~/api/types'
const props = defineProps<{ time: number, buffered: number, duration: number, markers: Marker[], storyboard?: PlaybackSession['storyboard'], chapters?: Chapter[] }>()
const emit = defineEmits<{ seek: [ms: number], hold: [on: boolean], chapters: [] }>()
const auth = useAuth()
/** Справа — сколько осталось или вся длительность: переключается нажатием и помнится */
const remaining = computed(() => auth.prefs.player.showRemaining)
const flip = () => auth.saveSettings({ player: { showRemaining: !remaining.value } }).catch(() => {})
const chapterAt = (ms: number) => props.chapters?.findLast(c => c.startMs <= ms)
const { t } = useI18n()
const chapterName = (c?: Chapter) => c && (c.title || t('player.chapterN', { n: props.chapters!.indexOf(c) + 1 }))
const track = useTemplateRef<HTMLElement>('track')
const hover = ref<{ x: number, ms: number } | null>(null)
const drag = ref<number | null>(null)
const shown = computed(() => drag.value ?? props.time)
const pct = (ms: number) => (props.duration ? clamp((ms / props.duration) * 100, 0, 100) : 0)
const label = (ms: number) => markerAt(props.markers, ms)
const current = computed(() => label(shown.value))

function at(e: PointerEvent) {
  const r = track.value!.getBoundingClientRect()
  // Плеер лежит набок: длина полосы на экране идёт сверху вниз
  const turned = r.height > r.width
  const width = turned ? r.height : r.width
  const p = clamp((turned ? e.clientY - r.top : e.clientX - r.left) / width, 0, 1)
  const half = (tipW.value ?? 176) / 2
  hover.value = { x: clamp(p * width, half, Math.max(half, width - half)), ms: p * props.duration }
  return p * props.duration
}
function down(e: PointerEvent) {
  if (e.button) return
  (e.currentTarget as Element).setPointerCapture(e.pointerId)
  drag.value = at(e)
  emit('hold', true)
}
function move(e: PointerEvent) {
  if (drag.value != null) drag.value = at(e)
  else if (e.pointerType !== 'touch') at(e)
}
function up() {
  if (drag.value != null) emit('seek', drag.value)
  drag.value = null
  hover.value = null
  emit('hold', false)
}
function cancel() { drag.value = null; hover.value = null; emit('hold', false) }
function keys(e: KeyboardEvent) {
  const to = e.key === 'Home' ? 0 : e.key === 'End' ? props.duration - 5000 : null
  if (to != null) { e.preventDefault(); e.stopPropagation(); emit('seek', to) }
}

// Превью: кадр из спрайта, уменьшенный до ширины подсказки
const { width: winW } = useWindowSize()
const tipW = computed(() => (props.storyboard ? (winW.value < 700 ? 128 : 200) : null))
const place = computed(() => (props.storyboard && hover.value ? boardPlace(props.storyboard, hover.value.ms) : null))
const sheets = useSheets(() => props.storyboard?.url)
watch(() => place.value?.sheet, n => sheets.want(n))
const thumb = computed(() => {
  const s = props.storyboard
  if (!s || !place.value || !tipW.value) return null
  // Нужный лист ещё в пути: пока виден кадр по соседству, если он есть
  const near = sheets.has(place.value.sheet) ? place.value : s.columns * s.rows === 1 ? { sheet: sheets.near(place.value.sheet, 3), i: 0 } : null
  const k = tipW.value / s.width
  // Показать нечего — остаётся только время: пустая рамка поверх видео хуже
  if (near?.sheet == null) return null
  const { sheet, i } = near
  return {
    width: `${tipW.value}px`, height: `${Math.round(s.height * k)}px`,
    backgroundImage: `url("${s.url.replace('{n}', String(sheet))}")`,
    backgroundSize: `${s.width * s.columns * k}px auto`,
    backgroundPosition: `-${(i % s.columns) * s.width * k}px -${Math.floor(i / s.columns) * s.height * k}px`,
  }
})
</script>

<template>
  <div class="tl-box">
    <div class="tl" role="slider" tabindex="0" :aria-label="$t('player.position')" aria-valuemin="0" :aria-valuemax="Math.round(duration / 1000)" :aria-valuenow="Math.round(shown / 1000)" :aria-valuetext="$t('player.positionOf', { a: clock(shown), b: clock(duration) })" @pointerdown="down" @pointermove="move" @pointerup="up" @pointercancel="cancel" @pointerleave="drag == null && (hover = null)" @keydown="keys">
      <div ref="track" class="tl__track">
        <i class="tl__buffer" :style="{ width: `${pct(buffered)}%` }" />
        <i v-for="m in markers" :key="m.id" class="tl__mark" :style="{ left: `${pct(m.startMs)}%`, width: `${pct(m.endMs) - pct(m.startMs)}%` }" />
        <i v-for="c in chapters?.slice(1)" :key="c.startMs" class="tl__cut" :style="{ left: `${pct(c.startMs)}%` }" />
        <i class="tl__played" :style="{ width: `${pct(shown)}%` }" /><i class="tl__knob" :style="{ left: `${pct(shown)}%` }" />
      </div>
    </div>
    <div class="tl__labels">
      <span class="tl__time">{{ clock(shown) }}</span>
      <button v-if="chapters?.length" type="button" class="mk tl__chapter" :aria-label="$t('player.chaptersNow', { name: chapterName(chapterAt(shown)) })" @click="$emit('chapters')">{{ chapterName(chapterAt(shown)) }}<Ic n="ph:caret-right" /></button>
      <!-- Таймкоды отметок: нажатие переносит к началу отрезка -->
      <span class="tl__marks"><button v-for="m in markers" :key="m.id" type="button" class="mk" :class="{ 'is-on': m === current }" @click="emit('seek', m.startMs)"><b>{{ clock(m.startMs) }}</b>{{ $t(`marker.${m.type}`) }}</button></span>
      <button type="button" class="tl__time tl__time--end" :aria-label="$t(remaining ? 'player.showTotal' : 'player.showLeft')" @click="flip">{{ remaining ? `−${clock(duration - shown)}` : clock(duration) }}</button>
    </div>
    <div v-if="hover" class="tl__tip" :style="{ left: `${hover.x}px`, width: tipW ? `${tipW}px` : 'auto' }">
      <span v-if="thumb" class="tl__thumb" :class="{ 'is-late': !sheets.has(place?.sheet) }" :style="thumb" />
      <span class="tl__tiptext">{{ clock(hover.ms) }}<span v-if="label(hover.ms)">{{ $t(`marker.${label(hover.ms)!.type}`) }}</span><span v-else-if="chapterAt(hover.ms)">{{ chapterName(chapterAt(hover.ms)) }}</span></span>
    </div>
  </div>
</template>
