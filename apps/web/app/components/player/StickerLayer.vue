<script setup lang="ts">
import type { StickerThrow } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
import type { Together } from '~/composables/useTogether'
// Стикеры на кадре. Пока один из них в руке, слой ловит нажатия: куда ткнули, туда у всех и прилетит
const props = defineProps<{ together: Together, stickers: Stickers, video: HTMLVideoElement | null, volume: number }>()
const { armed, size, hurl, grow } = props.stickers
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

const hand = shallowRef<{ x: number, y: number } | null>(null)
watch(armed, (a) => { if (a) measure(); else hand.value = null })
const at = (e: PointerEvent) => { hand.value = box.value && onPicture(box.value, e.offsetX, e.offsetY) }
function up(e: PointerEvent) {
  measure()
  at(e)
  if (hand.value) hurl(hand.value.x, hand.value.y)
  if (e.pointerType !== 'mouse') hand.value = null
}
const spot = (x: number, y: number, w: number) => { const b = box.value!; return { left: `${b.left + x * b.width}px`, top: `${b.top + y * b.height}px`, width: `${w * b.width}px` } }

const { play, on: loud } = useStickerSound(() => props.volume)
const heard = new Set<string>()
watch(() => props.together.stuck.value, (l) => {
  measure()
  for (const s of l) if (!heard.has(s.id)) { heard.add(s.id); if (!s.sticker.clipUrl) play(s.sticker.soundUrl) }
})
/** Имя — под последним стикером каждого: рядом они бы слиплись */
const signed = computed(() => new Set(new Map(props.together.stuck.value.map(s => [s.by, s.id])).values()))
/** Наклон у каждого броска свой, но у всех одинаковый. Примерку не наклоняем: очки должны сидеть ровно, и клип смотрят прямо */
const tilt = (s: StickerThrow) => (s.sticker.clipUrl || s.sticker.imageUrl?.startsWith('/stickers/') ? 0 : (Number.parseInt(s.id.slice(-2), 16) % 21) - 10 || 0)
</script>

<template>
  <div class="throws" :class="{ 'is-armed': armed }" @pointermove="at" @pointerup="up" @pointerleave="hand = null" @wheel.prevent="grow($event.deltaY < 0 ? 1.08 : 1 / 1.08)">
    <template v-if="box">
      <div v-for="s in together.stuck.value" :key="s.id" class="throws__one" :style="{ ...spot(s.x, s.y, s.size), '--tilt': `${tilt(s)}deg`, '--life': `${s.life ?? 5000}ms` }"><StickerFace :s="s.sticker" :volume="loud ? volume : 0" /><small v-if="signed.has(s.id)">{{ s.name }}</small></div>
      <div v-if="armed && hand" class="throws__hand" :style="spot(hand.x, hand.y, size)"><StickerFace :s="armed" /></div>
    </template>
  </div>
</template>
