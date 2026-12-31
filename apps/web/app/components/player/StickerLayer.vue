<script setup lang="ts">
import type { Stickers } from '~/composables/useStickers'
import type { Together } from '~/composables/useTogether'
// Стикеры на кадре. Пока один из них в руке, на кадре виден предпросмотр: куда ткнули, туда у всех и прилетит. Колесо — размер, с Shift — поворот; два пальца — и то и другое
const props = defineProps<{ together: Together, stickers: Stickers, video: HTMLVideoElement | null, volume: number }>()
const { armed, size, place, turn, sent, rotate, hurl, grow } = props.stickers
const box = shallowRef<Frame | null>(null)
function measure() {
  const v = props.video
  if (!v?.offsetWidth) return
  const b = pictureBox(v.offsetWidth, v.offsetHeight, v.videoWidth / v.videoHeight, getComputedStyle(v).objectFit)
  box.value = { ...b, left: b.left + v.offsetLeft, top: b.top + v.offsetTop }
}
useResizeObserver(() => props.video, measure)
useEventListener(() => props.video, 'loadedmetadata', measure)
onMounted(measure)

watch(armed, (a) => { if (a) measure() })
function at(e: PointerEvent) {
  const p = box.value && onPicture(box.value, e.offsetX, e.offsetY)
  if (p) place.value = p
  return !!p
}
const fingers = new Map<number, { x: number, y: number }>()
/** Вторым пальцем меняли размер и поворот — отпустил, а мем ещё в руке */
let shaping = false
const between = () => { const [a, b] = [...fingers.values()] as [{ x: number, y: number }, { x: number, y: number }]; return { far: Math.hypot(b.x - a.x, b.y - a.y), angle: Math.atan2(b.y - a.y, b.x - a.x) * 180 / Math.PI } }
function down(e: PointerEvent) {
  fingers.set(e.pointerId, { x: e.clientX, y: e.clientY })
  if (fingers.size > 1) shaping = true
  else at(e)
}
function move(e: PointerEvent) {
  const f = { x: e.clientX, y: e.clientY }
  if (fingers.size === 2 && fingers.has(e.pointerId)) {
    const was = between()
    fingers.set(e.pointerId, f)
    const now = between()
    if (was.far > 0) grow(now.far / was.far)
    rotate(turned(now.angle - was.angle))
    return
  }
  if (!shaping) at(e)
}
function up(e: PointerEvent) {
  fingers.delete(e.pointerId)
  if (shaping) { if (!fingers.size) shaping = false; return }
  measure()
  if (at(e)) hurl()
}
function lost(e: PointerEvent) { fingers.delete(e.pointerId); if (!fingers.size) shaping = false }
// Shift превращает колесо в боковое
function wheel(e: WheelEvent) { const by = e.deltaY || e.deltaX; if (e.shiftKey) rotate(by < 0 ? -5 : 5); else if (by) grow(by < 0 ? 1.08 : 1 / 1.08) }
const spot = (x: number, y: number, w: number) => { const b = box.value!; return { left: `${b.left + x * b.width}px`, top: `${b.top + y * b.height}px`, width: `${w * b.width}px` } }

const { play, on: loud } = useStickerSound(() => props.volume)
const heard = new Set<string>()
watch(() => props.together.stuck.value, (l) => {
  measure()
  for (const s of l) if (!heard.has(s.id)) { heard.add(s.id); if (!s.sticker.clipUrl) play(s.sticker.soundUrl) }
})
/** Имя — под последним стикером каждого: рядом они бы слиплись */
const signed = computed(() => new Set(new Map(props.together.stuck.value.map(s => [s.by, s.id])).values()))
</script>

<template>
  <div class="throws" :class="{ 'is-armed': armed }" @pointerdown="down" @pointermove="move" @pointerup="up" @pointercancel="lost" @pointerleave="lost" @wheel.prevent="wheel">
    <template v-if="box">
      <div v-for="s in together.stuck.value" :key="s.id" class="throws__one" :style="{ ...spot(s.x, s.y, s.size), '--tilt': `${tiltOf(s)}deg`, '--life': `${s.life ?? 5000}ms` }"><StickerFace :s="s.sticker" :volume="loud ? volume : 0" /><small v-if="signed.has(s.id)">{{ s.name }}</small></div>
      <div v-if="armed && !sent" class="throws__hand" :style="{ ...spot(place.x, place.y, size), '--tilt': `${turn ?? 0}deg` }"><StickerFace :s="armed" /></div>
    </template>
  </div>
</template>
