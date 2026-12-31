<script setup lang="ts">
import type { Sticker } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
// Чем кидаться: мемы со звуком, картинки, эмодзи, клипы и гифки — одной линией внизу кадра. Первое нажатие — мем в руке и слышен только себе. Дальше ткнуть в кадр, нажать ещё раз или сразу перетащить
const props = defineProps<{ stickers: Stickers }>()
const { open, armed, gifs, own, voices, props: drawn, emoji, busy, grow, rotate, arm, hurl, canVoice, add, voicing, voice, save, borrow, mute, drop } = props.stickers
const { access, kind, q, found, state, load, again } = gifs
const { t } = useI18n()
const ui = useUi()
type Tab = 'own' | GifKind
const tab = computed<Tab>({ get: () => kind.value ?? 'own', set: (k) => { kind.value = k === 'own' ? null : k; arm(null); voicing.value = null } })
const tabs = computed<Tab[]>(() => ['own', ...(access.value ? ['clips', 'gifs', 'stickers'] as const : [])])
const line = useTemplateRef<{ el: HTMLElement | null }>('line')
const row = computed(() => line.value?.el)
// Домотали почти до конца — берём ещё
useInfiniteScroll(row, load, { direction: 'right', distance: 600, canLoadMore: () => !!kind.value && state.value === 'idle' })
watch([tab, q], () => { if (row.value) row.value.scrollLeft = 0 })
const groups = computed(() => [own.value, drawn.value, emoji])

// ─── Звук ───
let playing: HTMLAudioElement | null = null
function hear(url: string) { playing?.pause(); playing = new Audio(url); playing.volume = 0.8; playing.play().catch(() => {}) }
onBeforeUnmount(() => playing?.pause())
/** Потащили и отпустили на той же плитке: это всё ещё первое нажатие */
let carried: Sticker | null = null
function tap(s: Sticker) {
  if (armed.value?.id === s.id && carried?.id !== s.id) { playing?.pause(); hurl(); return }
  carried = null
  arm(s)
  playing?.pause()
  const url = s.clipUrl ?? s.soundUrl
  if (url) hear(url)
}
const file = () => browse(sound.value)
/** Свои и друзей звуки уже под рукой: искать файл второй раз незачем */
const ready = (s: Sticker) => voices.value.filter(x => x.id !== s.id).map(x => ({ icon: 'ph:music-note', label: `${x.soundIcon ?? SOUND_ICONS[0]} ${x.name}`, act: async () => { await borrow(s, x); hear(x.soundUrl!) } }))
function voiced(s: Sticker, el: Element) {
  const gif = isGif(s)
  if (gif && !voices.value.length) { ui.toast(t('stick.first')); return }
  if (!gif && !s.soundUrl && !voices.value.length) { file(); return }
  ui.openMenu(t(s.soundUrl ? 'stick.sound' : 'stick.voice'), [
    ...(s.soundUrl ? [{ icon: 'ph:play', label: t('stick.hear'), act: () => hear(s.soundUrl!) }] : []),
    ...(s.soundUrl && !gif ? [{ icon: 'ph:smiley', label: t('stick.icon'), act: () => { voicing.value = { to: s, file: null, sound: null } } }] : []),
    ...(gif ? [] : [{ icon: s.soundUrl ? 'ph:music-note' : 'ph:folder-open', label: t(s.soundUrl ? 'stick.replace' : 'stick.file'), act: file }]),
    ...(s.soundUrl ? [{ icon: 'ph:speaker-slash', label: t('stick.mute'), act: () => { mute(s) } }] : ready(s)),
  ], el)
}

/** Держишь — крутится дальше: до «вверх ногами» по одному нажатию было бы долго */
let spinning: ReturnType<typeof setTimeout> | undefined
function spin(way: number, wait = 350) { rotate(15 * way); spinning = setTimeout(spin, wait, way, 90) }
useEventListener(window, ['pointerup', 'pointercancel', 'blur'], () => clearTimeout(spinning))
onBeforeUnmount(() => clearTimeout(spinning))

// ─── Файлы: из окна выбора, перетащили или вставили ───
const image = useTemplateRef<HTMLInputElement>('image')
const sound = useTemplateRef<HTMLInputElement>('sound')
/** `asSound` — из видео нужен только звук */
function give(f?: File, asSound = false) {
  if (!f || busy.value) return
  if (f.type.startsWith('image/') || (isFilm(f) && !asSound)) { tab.value = 'own'; add(f); return }
  const to = armed.value
  // Звук сам по себе не бывает: ему нужна картинка
  if (to && canVoice(to) && !isGif(to)) voice(f, to)
  else ui.toast(t('stick.first'))
}
/** Окно выбора файла выбивает браузер из полного экрана. Вернуть его можно только вслед за нажатием — ждём ближайшего */
let was = false
let regain = false
function browse(el: HTMLInputElement | null) { was = !!document.fullscreenElement; el?.click() }
function chosen(e: Event) {
  const el = e.target as HTMLInputElement
  regain = was
  give(el.files?.[0], el === sound.value)
  el.value = ''
}
useEventListener(window, 'click', () => {
  if (regain && !document.fullscreenElement) document.documentElement.requestFullscreen?.().catch(() => {})
  regain = false
}, { capture: true })
useEventListener(window, 'paste', (e: ClipboardEvent) => { const f = e.clipboardData?.files[0]; if (f) { e.preventDefault(); give(f) } })

/** Палец не держит плитку: дальше его ведёт слой на кадре */
let from: { s: Sticker, x: number, y: number } | null = null
function down(e: PointerEvent, s: Sticker) { carried = null; (e.target as Element).releasePointerCapture?.(e.pointerId); from = { s, x: e.clientX, y: e.clientY } }
useEventListener(window, 'pointermove', (e: PointerEvent) => { if (from && Math.hypot(e.clientX - from.x, e.clientY - from.y) > 12) { if (armed.value?.id !== from.s.id) { arm(from.s); carried = from.s } from = null } })
useEventListener(window, ['pointerup', 'pointercancel'], () => { from = null })
</script>

<template>
  <div class="tray" role="group" :aria-label="$t('stick.title')" @dragover.prevent @drop.prevent="give($event.dataTransfer?.files[0])">
    <div class="tray__top">
      <div class="tray__tabs" role="tablist" :aria-label="$t('stick.title')"><button v-for="k in tabs" :key="k" type="button" role="tab" :aria-selected="tab === k" @click="tab = k">{{ $t(`stick.tab.${k}`) }}</button></div>
      <!-- Надпись в поле — условие KLIPY, поэтому не переводится -->
      <input v-if="kind" v-model="q" class="input input--sm tray__find" type="search" maxlength="80" enterkeyhint="search" autocomplete="off" placeholder="Search KLIPY" :aria-label="$t('stick.find')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
      <p v-else class="tray__hint" role="status">{{ $t(armed ? 'stick.aim' : 'stick.pick') }}</p>
      <div v-if="armed" class="tray__tools">
        <button v-if="canVoice(armed)" type="button" class="btn btn--text" :disabled="busy" aria-haspopup="menu" @click="voiced(armed, $event.currentTarget as Element)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:music-note'" :class="{ spin: busy }" /><span>{{ $t(armed.soundUrl ? 'stick.sound' : 'stick.voice') }}</span></button>
        <button v-if="armed.mine" type="button" class="icon-btn" :disabled="busy" :aria-label="$t('stick.remove')" :title="$t('stick.remove')" @click="drop(armed)"><Ic n="ph:trash" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.left')" :title="$t('stick.left')" @pointerdown="spin(-1)" @click="$event.detail || rotate(-15)"><Ic n="ph:arrow-counter-clockwise" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.right')" :title="$t('stick.right')" @pointerdown="spin(1)" @click="$event.detail || rotate(15)"><Ic n="ph:arrow-clockwise" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.smaller')" :title="$t('stick.smaller')" @click="grow(1 / 1.25)"><Ic n="ph:minus" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.bigger')" :title="$t('stick.bigger')" @click="grow(1.25)"><Ic n="ph:plus" /></button>
      </div>
      <button type="button" class="icon-btn tray__close" :aria-label="$t('act.close')" :title="$t('act.close')" @click="open = false"><Ic n="ph:x" /></button>
    </div>
    <SoundForm v-if="voicing" :key="`${voicing.to?.id} ${voicing.file?.name}`" :what="voicing" :many="voices.length" :busy="busy" @save="save" @cancel="voicing = null" />
    <ScrollLine v-else ref="line" class="tray__line" :class="{ 'tray__line--gifs': kind }">
      <template v-if="kind">
        <button v-for="g in found" :key="g.slug" type="button" class="tray__one" :aria-pressed="armed?.id === g.id" :aria-label="g.name || $t('stick.gif')" :title="g.name" @pointerdown="down($event, g)" @click="tap(g)"><img class="stick" :class="{ 'is-cut': kind === 'stickers' }" :src="g.thumb" :style="{ aspectRatio: `${g.width} / ${g.height}` }" alt="" loading="lazy" referrerpolicy="no-referrer" draggable="false"><SoundIcon v-if="armed?.id === g.id && armed.soundUrl" class="tray__note" :icon="armed.soundIcon" :color="armed.soundColor" /></button>
        <Ic v-if="state === 'busy'" n="ph:circle-notch" class="spin" />
        <p v-else-if="state !== 'idle'" class="tray__say" role="status">{{ $t(`stick.${state}`) }}<button v-if="state === 'failed'" type="button" class="btn btn--text" @click="found.length ? load() : again()">{{ $t('act.retry') }}</button></p>
        <p v-else-if="!found.length" class="tray__say" role="status">{{ $t('stick.none') }}</p>
      </template>
      <template v-else>
        <button type="button" class="tray__one tray__add" :disabled="busy" @click="browse(image)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:image-square'" :class="{ spin: busy }" /><span>{{ $t('stick.add') }}</span></button>
        <template v-for="(g, n) in groups" :key="n"><button v-for="s in g" :key="s.id" type="button" class="tray__one" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="tap(s)"><StickerFace :s="s" /><SoundIcon v-if="s.soundIcon" class="tray__note" :icon="s.soundIcon" :color="s.soundColor" /><Ic v-else-if="s.soundUrl || s.clipUrl" :n="s.clipUrl ? 'ph:play-fill' : 'ph:music-note-fill'" class="tray__note" /></button></template>
      </template>
    </ScrollLine>
    <input ref="image" type="file" hidden accept="image/png,image/jpeg,image/webp,image/gif,video/mp4,video/quicktime,video/webm" @change="chosen" @cancel="chosen">
    <input ref="sound" type="file" hidden accept="audio/*,video/mp4,video/webm" @change="chosen" @cancel="chosen">
  </div>
</template>
