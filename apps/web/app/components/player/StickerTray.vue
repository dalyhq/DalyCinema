<script setup lang="ts">
import type { Sticker } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
// Чем кидаться: свои мемы, примерка и эмодзи одной линией внизу кадра. Нажать и ткнуть в кадр или сразу перетащить
const props = defineProps<{ stickers: Stickers }>()
const { open, armed, gifs, own, props: drawn, emoji, busy, grow, pick, add, cutting, voice, sounds, mute, drop } = props.stickers
const { access, kind, q, found, state, load, again } = gifs
const { t } = useI18n()
const ui = useUi()
const TABS = [null, 'gifs', 'stickers'] as const
const row = useTemplateRef<HTMLElement>('row')
// Домотали почти до конца — берём ещё
useInfiniteScroll(row, load, { direction: 'right', distance: 600, canLoadMore: () => !!kind.value && state.value === 'idle' })
/** Обычное колесо крутится вверх-вниз, а линия идёт вбок */
const wheel = (e: WheelEvent) => { if (row.value && Math.abs(e.deltaY) > Math.abs(e.deltaX)) { e.preventDefault(); row.value.scrollLeft += e.deltaY * (e.deltaMode ? 32 : 1) } }
// Стрелки по краям: по ним видно, что линия продолжается
const { arrivedState: edge, measure } = useScroll(row, { offset: { left: 4, right: 4 } })
useResizeObserver(row, measure)
watch(() => [kind.value, own.value.length, found.value.length, cutting.value], () => nextTick(measure))
const leaf = (to: 1 | -1) => row.value?.scrollBy({ left: to * row.value.clientWidth * 0.8, behavior: 'smooth' })
watch(() => [kind.value, q.value], () => { if (row.value) row.value.scrollLeft = 0 })
const groups = computed(() => [own.value, drawn.value, emoji])

// ─── Файлы: из окна выбора, перетащили или вставили ───
const image = useTemplateRef<HTMLInputElement>('image')
const sound = useTemplateRef<HTMLInputElement>('sound')
function give(f?: File) {
  if (!f || busy.value) return
  if (f.type.startsWith('image/')) add(f)
  else if (armed.value?.mine) sounds(armed.value, f)
  else ui.toast(t('stick.whom'))
}
/** Окно выбора файла выбивает браузер из полного экрана. Вернуть его можно только вслед за нажатием — ждём ближайшего */
let was = false
let regain = false
function browse(el: HTMLInputElement | null) { was = !!document.fullscreenElement; el?.click() }
function chosen(e: Event) {
  const el = e.target as HTMLInputElement
  regain = was
  give(el.files?.[0])
  el.value = ''
}
useEventListener(window, 'click', () => {
  if (regain && !document.fullscreenElement) document.documentElement.requestFullscreen?.().catch(() => {})
  regain = false
}, { capture: true })
useEventListener(window, 'paste', (e: ClipboardEvent) => { const f = e.clipboardData?.files[0]; if (f) { e.preventDefault(); give(f) } })

const hear = (url: string) => { const a = new Audio(url); a.volume = 0.8; a.play().catch(() => {}) }
const voiced = (s: Sticker, el: Element) => ui.openMenu(t('stick.sound'), [
  { icon: 'ph:play', label: t('stick.hear'), act: () => hear(s.soundUrl!) },
  { icon: 'ph:music-note', label: t('stick.replace'), act: () => browse(sound.value) },
  { icon: 'ph:speaker-slash', label: t('stick.mute'), act: () => { mute(s) } },
], el)

/** Палец не держит плитку: дальше его ведёт слой на кадре */
let from: { s: Sticker, x: number, y: number } | null = null
function down(e: PointerEvent, s: Sticker) { (e.target as Element).releasePointerCapture?.(e.pointerId); from = { s, x: e.clientX, y: e.clientY } }
useEventListener(window, 'pointermove', (e: PointerEvent) => { if (from && Math.hypot(e.clientX - from.x, e.clientY - from.y) > 12) { armed.value = from.s; from = null } })
useEventListener(window, ['pointerup', 'pointercancel'], () => { from = null })
</script>

<template>
  <div class="tray" role="group" :aria-label="$t('stick.title')" @dragover.prevent @drop.prevent="give($event.dataTransfer?.files[0])">
    <div class="tray__top">
      <div v-if="access" class="tray__tabs" role="tablist" :aria-label="$t('stick.title')"><button v-for="k in TABS" :key="k ?? 'own'" type="button" role="tab" :aria-selected="kind === k" @click="kind = k">{{ $t(`stick.tab.${k ?? 'own'}`) }}</button></div>
      <!-- Надпись в поле — условие KLIPY, поэтому не переводится -->
      <input v-if="kind" v-model="q" class="input input--sm tray__find" type="search" maxlength="80" enterkeyhint="search" autocomplete="off" placeholder="Search KLIPY" :aria-label="$t('stick.find')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
      <p v-else class="tray__hint" role="status">{{ $t(armed ? 'stick.aim' : 'stick.pick') }}</p>
      <div v-if="armed" class="tray__tools">
        <template v-if="armed.mine && !kind && !cutting">
          <button v-if="armed.soundUrl" type="button" class="btn btn--text" :disabled="busy" aria-haspopup="menu" @click="voiced(armed, $event.currentTarget as Element)"><Ic n="ph:music-note" /><span>{{ $t('stick.sound') }}</span></button>
          <button v-else type="button" class="btn btn--text" :disabled="busy" @click="browse(sound)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:music-note'" :class="{ spin: busy }" /><span>{{ $t('stick.voice') }}</span></button>
          <button type="button" class="icon-btn" :disabled="busy" :aria-label="$t('stick.remove')" :title="$t('stick.remove')" @click="drop(armed)"><Ic n="ph:trash" /></button>
        </template>
        <button type="button" class="icon-btn" :aria-label="$t('stick.smaller')" :title="$t('stick.smaller')" @click="grow(1 / 1.25)"><Ic n="ph:minus" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.bigger')" :title="$t('stick.bigger')" @click="grow(1.25)"><Ic n="ph:plus" /></button>
      </div>
      <button type="button" class="icon-btn tray__close" :aria-label="$t('act.close')" :title="$t('act.close')" @click="open = false"><Ic n="ph:x" /></button>
    </div>
    <SoundCut v-if="cutting" :key="cutting.file.name" :sound="cutting.sound" :busy="busy" @pick="voice(cutting.s, cutting.file, $event)" @cancel="cutting = null" />
    <div v-else class="tray__line">
      <div ref="row" class="tray__row" :class="{ 'tray__row--gifs': kind }" @wheel="wheel">
        <template v-if="kind">
          <button v-for="g in found" :key="g.slug" type="button" class="tray__one" :aria-pressed="armed?.id === g.id" :aria-label="g.name || $t('stick.gif')" :title="g.name" @pointerdown="down($event, g)" @click="pick(g)"><img class="stick" :class="{ 'is-cut': kind === 'stickers' }" :src="g.thumb" :style="{ aspectRatio: `${g.width} / ${g.height}` }" alt="" loading="lazy" referrerpolicy="no-referrer" draggable="false"></button>
          <Ic v-if="state === 'busy'" n="ph:circle-notch" class="spin" />
          <p v-else-if="state !== 'idle'" class="tray__say" role="status">{{ $t(`stick.${state}`) }}<button v-if="state === 'failed'" type="button" class="btn btn--text" @click="found.length ? load() : again()">{{ $t('act.retry') }}</button></p>
          <p v-else-if="!found.length" class="tray__say" role="status">{{ $t('stick.none') }}</p>
        </template>
        <template v-else>
          <button type="button" class="tray__one tray__add" :disabled="busy" @click="browse(image)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:image-square'" :class="{ spin: busy }" /><span>{{ $t('stick.add') }}</span></button>
          <template v-for="(g, n) in groups" :key="n"><button v-for="s in g" :key="s.id" type="button" class="tray__one" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="pick(s)"><StickerFace :s="s" /><Ic v-if="s.soundUrl" n="ph:music-note-fill" class="tray__note" /></button></template>
        </template>
      </div>
      <button v-if="!edge.left" type="button" class="tray__leaf" tabindex="-1" aria-hidden="true" @click="leaf(-1)"><Ic n="ph:caret-left" /></button>
      <button v-if="!edge.right" type="button" class="tray__leaf tray__leaf--on" tabindex="-1" aria-hidden="true" @click="leaf(1)"><Ic n="ph:caret-right" /></button>
    </div>
    <input ref="image" type="file" hidden accept="image/png,image/jpeg,image/webp,image/gif" @change="chosen" @cancel="chosen">
    <input ref="sound" type="file" hidden accept="audio/*,video/mp4,video/webm" @change="chosen" @cancel="chosen">
  </div>
</template>
