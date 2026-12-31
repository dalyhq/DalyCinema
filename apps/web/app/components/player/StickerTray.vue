<script setup lang="ts">
import type { Sticker } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
// Чем кидаться: свои мемы, примерка и эмодзи одной сеткой на месте чата. Нажать и ткнуть в кадр или сразу перетащить
const props = defineProps<{ stickers: Stickers }>()
const { open, armed, gifs, own, props: drawn, emoji, busy, grow, pick, add, cutting, voice, sounds, mute, drop } = props.stickers
const { access, kind, q, found, state, load, again } = gifs
const { t } = useI18n()
const ui = useUi()
const TABS = [null, 'gifs', 'stickers'] as const
const grid = useTemplateRef<HTMLElement>('grid')
// Домотали почти до конца — берём ещё
useInfiniteScroll(grid, load, { distance: 400, canLoadMore: () => !!kind.value && state.value === 'idle' })
watch(() => [kind.value, q.value], () => { if (grid.value) grid.value.scrollTop = 0 })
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
      <p v-else class="tray__title">{{ $t('stick.title') }}</p>
      <button type="button" class="icon-btn" :aria-label="$t('stick.chat')" :title="$t('stick.chat')" @click="open = false"><Ic n="ph:chat-circle" /></button>
    </div>
    <!-- Надпись в поле — условие KLIPY, поэтому не переводится -->
    <input v-if="kind" v-model="q" class="input input--sm tray__find" type="search" maxlength="80" enterkeyhint="search" autocomplete="off" placeholder="Search KLIPY" :aria-label="$t('stick.find')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
    <div v-if="kind" ref="grid" class="tray__grid tray__grid--gifs">
      <button v-for="g in found" :key="g.slug" type="button" class="tray__one" :aria-pressed="armed?.id === g.id" :aria-label="g.name || $t('stick.gif')" :title="g.name" @pointerdown="down($event, g)" @click="pick(g)"><img class="stick" :class="{ 'is-cut': kind === 'stickers' }" :src="g.thumb" alt="" loading="lazy" referrerpolicy="no-referrer" draggable="false"></button>
      <p v-if="state === 'busy'" class="tray__say"><Ic n="ph:circle-notch" class="spin" /></p>
      <p v-else-if="state !== 'idle'" class="tray__say" role="status">{{ $t(`stick.${state}`) }}<button v-if="state === 'failed'" type="button" class="btn btn--text" @click="found.length ? load() : again()">{{ $t('act.retry') }}</button></p>
      <p v-else-if="!found.length" class="tray__say" role="status">{{ $t('stick.none') }}</p>
    </div>
    <div v-else class="tray__grid">
      <button type="button" class="tray__one tray__add" :disabled="busy" @click="browse(image)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:image-square'" :class="{ spin: busy }" /><span>{{ $t('stick.add') }}</span></button>
      <template v-for="(g, n) in groups" :key="n"><button v-for="s in g" :key="s.id" type="button" class="tray__one" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="pick(s)"><StickerFace :s="s" /><Ic v-if="s.soundUrl" n="ph:music-note-fill" class="tray__note" /></button></template>
    </div>
    <SoundCut v-if="cutting" :key="cutting.file.name" :sound="cutting.sound" :busy="busy" @pick="voice(cutting.s, cutting.file, $event)" @cancel="cutting = null" />
    <div v-else class="tray__foot">
      <template v-if="armed?.mine">
        <button v-if="armed.soundUrl" type="button" class="btn btn--text" :disabled="busy" aria-haspopup="menu" @click="voiced(armed, $event.currentTarget as Element)"><Ic n="ph:music-note" /><span>{{ $t('stick.sound') }}</span></button>
        <button v-else type="button" class="btn btn--text" :disabled="busy" @click="browse(sound)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:music-note'" :class="{ spin: busy }" /><span>{{ $t('stick.voice') }}</span></button>
        <button type="button" class="icon-btn" :disabled="busy" :aria-label="$t('stick.remove')" :title="$t('stick.remove')" @click="drop(armed)"><Ic n="ph:trash" /></button>
      </template>
      <p v-else class="tray__hint" role="status">{{ $t(armed ? 'stick.aim' : 'stick.pick') }}</p>
      <template v-if="armed">
        <button type="button" class="icon-btn tray__size" :aria-label="$t('stick.smaller')" :title="$t('stick.smaller')" @click="grow(1 / 1.25)"><Ic n="ph:minus" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.bigger')" :title="$t('stick.bigger')" @click="grow(1.25)"><Ic n="ph:plus" /></button>
      </template>
    </div>
    <input ref="image" type="file" hidden accept="image/png,image/jpeg,image/webp,image/gif" @change="chosen" @cancel="chosen">
    <input ref="sound" type="file" hidden accept="audio/*,video/mp4,video/webm" @change="chosen" @cancel="chosen">
  </div>
</template>
