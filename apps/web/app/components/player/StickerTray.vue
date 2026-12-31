<script setup lang="ts">
import type { Sticker } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
// Чем кидаться: свои мемы, примерка и эмодзи, звуки, гифки — одной линией внизу кадра. Нажать и ткнуть в кадр или сразу перетащить
const props = defineProps<{ stickers: Stickers }>()
const { open, armed, gifs, own, sounds, props: drawn, emoji, busy, grow, pick, hurl, add, voicing, voice, save, borrow, mute, drop } = props.stickers
const { access, kind, q, found, state, load, again } = gifs
const { t } = useI18n()
const ui = useUi()
type Tab = 'own' | 'sounds' | GifKind
const picked = ref<'own' | 'sounds'>('own')
const tab = computed<Tab>({ get: () => kind.value ?? picked.value, set: (k) => { if (k === 'own' || k === 'sounds') { picked.value = k; kind.value = null } else kind.value = k; armed.value = null; voicing.value = null } })
const tabs = computed<Tab[]>(() => ['own', 'sounds', ...(access.value ? ['gifs', 'clips', 'stickers'] as const : [])])
const line = useTemplateRef<{ el: HTMLElement | null }>('line')
const row = computed(() => line.value?.el)
// Домотали почти до конца — берём ещё
useInfiniteScroll(row, load, { direction: 'right', distance: 600, canLoadMore: () => !!kind.value && state.value === 'idle' })
watch([tab, q], () => { if (row.value) row.value.scrollLeft = 0 })
const groups = computed(() => [own.value, drawn.value, emoji])
const hint = computed(() => (tab.value === 'sounds' || tab.value === 'clips' ? (armed.value ? 'stick.again' : 'stick.try') : armed.value ? 'stick.aim' : 'stick.pick'))

// ─── Звук ───
let playing: HTMLAudioElement | null = null
function hear(url: string) { playing?.pause(); playing = new Audio(url); playing.volume = 0.8; playing.play().catch(() => {}) }
onBeforeUnmount(() => playing?.pause())
/** Первое нажатие слышно только себе, второе — всей комнате */
function tap(s: Sticker) {
  if (armed.value?.id !== s.id) { armed.value = s; hear((s.clipUrl ?? s.soundUrl)!); return }
  playing?.pause()
  hurl(0.25 + Math.random() * 0.5, 0.2 + Math.random() * 0.4)
}
const file = () => browse(sound.value)
/** Свои и друзей звуки уже под рукой: искать файл второй раз незачем */
const ready = (s: Sticker) => sounds.value.map(x => ({ icon: 'ph:music-note', label: `${x.soundIcon ?? SOUND_ICONS[0]} ${x.name}`, act: () => { borrow(s, x) } }))
const voiced = (s: Sticker, el: Element) => ui.openMenu(t(s.soundUrl ? 'stick.sound' : 'stick.voice'), s.soundUrl
  ? [
      { icon: 'ph:play', label: t('stick.hear'), act: () => hear(s.soundUrl!) },
      { icon: 'ph:smiley', label: t('stick.icon'), act: () => { voicing.value = { to: s, file: null, sound: null } } },
      { icon: 'ph:music-note', label: t('stick.replace'), act: file },
      { icon: 'ph:speaker-slash', label: t('stick.mute'), act: () => { mute(s) } },
    ]
  : [{ icon: 'ph:folder-open', label: t('stick.file'), act: file }, ...ready(s)], el)

// ─── Файлы: из окна выбора, перетащили или вставили ───
const image = useTemplateRef<HTMLInputElement>('image')
const sound = useTemplateRef<HTMLInputElement>('sound')
function give(f?: File) {
  if (!f || busy.value) return
  if (f.type.startsWith('image/')) { tab.value = 'own'; add(f); return }
  const to = armed.value?.mine && !armed.value.bare ? armed.value : null
  // Мема в руке нет — значит, это звук сам по себе
  if (!to) tab.value = 'sounds'
  voice(f, to)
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

/** Палец не держит плитку: дальше его ведёт слой на кадре */
let from: { s: Sticker, x: number, y: number } | null = null
function down(e: PointerEvent, s: Sticker) { (e.target as Element).releasePointerCapture?.(e.pointerId); from = { s, x: e.clientX, y: e.clientY } }
useEventListener(window, 'pointermove', (e: PointerEvent) => { if (from && Math.hypot(e.clientX - from.x, e.clientY - from.y) > 12) { armed.value = from.s; from = null } })
useEventListener(window, ['pointerup', 'pointercancel'], () => { from = null })
</script>

<template>
  <div class="tray" role="group" :aria-label="$t('stick.title')" @dragover.prevent @drop.prevent="give($event.dataTransfer?.files[0])">
    <div class="tray__top">
      <div class="tray__tabs" role="tablist" :aria-label="$t('stick.title')"><button v-for="k in tabs" :key="k" type="button" role="tab" :aria-selected="tab === k" @click="tab = k">{{ $t(`stick.tab.${k}`) }}</button></div>
      <!-- Надпись в поле — условие KLIPY, поэтому не переводится -->
      <input v-if="kind" v-model="q" class="input input--sm tray__find" type="search" maxlength="80" enterkeyhint="search" autocomplete="off" placeholder="Search KLIPY" :aria-label="$t('stick.find')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
      <p v-else class="tray__hint" role="status">{{ $t(hint) }}</p>
      <div v-if="armed" class="tray__tools">
        <template v-if="armed.mine && !kind && !voicing">
          <button v-if="armed.bare" type="button" class="btn btn--text" :disabled="busy" @click="voicing = { to: armed, file: null, sound: null }"><Ic n="ph:smiley" /><span>{{ $t('stick.icon') }}</span></button>
          <button v-else type="button" class="btn btn--text" :disabled="busy" :aria-haspopup="armed.soundUrl || sounds.length ? 'menu' : undefined" @click="armed.soundUrl || sounds.length ? voiced(armed, $event.currentTarget as Element) : file()"><Ic :n="busy ? 'ph:circle-notch' : 'ph:music-note'" :class="{ spin: busy }" /><span>{{ $t(armed.soundUrl ? 'stick.sound' : 'stick.voice') }}</span></button>
          <button type="button" class="icon-btn" :disabled="busy" :aria-label="$t(armed.bare ? 'stick.erase' : 'stick.remove')" :title="$t(armed.bare ? 'stick.erase' : 'stick.remove')" @click="drop(armed)"><Ic n="ph:trash" /></button>
        </template>
        <button type="button" class="icon-btn" :aria-label="$t('stick.smaller')" :title="$t('stick.smaller')" @click="grow(1 / 1.25)"><Ic n="ph:minus" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.bigger')" :title="$t('stick.bigger')" @click="grow(1.25)"><Ic n="ph:plus" /></button>
      </div>
      <button type="button" class="icon-btn tray__close" :aria-label="$t('act.close')" :title="$t('act.close')" @click="open = false"><Ic n="ph:x" /></button>
    </div>
    <SoundForm v-if="voicing" :key="`${voicing.to?.id} ${voicing.file?.name}`" :what="voicing" :many="sounds.length" :busy="busy" @save="save" @cancel="voicing = null" />
    <ScrollLine v-else ref="line" class="tray__line" :class="{ 'tray__line--gifs': kind }">
      <template v-if="kind">
        <button v-for="g in found" :key="g.slug" type="button" class="tray__one" :aria-pressed="armed?.id === g.id" :aria-label="g.name || $t('stick.gif')" :title="g.name" @pointerdown="down($event, g)" @click="g.clipUrl ? tap(g) : pick(g)"><img class="stick" :class="{ 'is-cut': kind === 'stickers' }" :src="g.thumb" :style="{ aspectRatio: `${g.width} / ${g.height}` }" alt="" loading="lazy" referrerpolicy="no-referrer" draggable="false"></button>
        <Ic v-if="state === 'busy'" n="ph:circle-notch" class="spin" />
        <p v-else-if="state !== 'idle'" class="tray__say" role="status">{{ $t(`stick.${state}`) }}<button v-if="state === 'failed'" type="button" class="btn btn--text" @click="found.length ? load() : again()">{{ $t('act.retry') }}</button></p>
        <p v-else-if="!found.length" class="tray__say" role="status">{{ $t('stick.none') }}</p>
      </template>
      <template v-else-if="tab === 'sounds'">
        <button type="button" class="tray__one tray__add tray__one--sound" :disabled="busy" @click="file"><Ic :n="busy ? 'ph:circle-notch' : 'ph:music-note'" :class="{ spin: busy }" /><span>{{ $t('stick.mine') }}</span></button>
        <button v-for="s in sounds" :key="s.id" type="button" class="tray__one tray__one--sound" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="tap(s)"><SoundIcon :icon="s.soundIcon" :color="s.soundColor" /><span>{{ s.name }}</span></button>
      </template>
      <template v-else>
        <button type="button" class="tray__one tray__add" :disabled="busy" @click="browse(image)"><Ic :n="busy ? 'ph:circle-notch' : 'ph:image-square'" :class="{ spin: busy }" /><span>{{ $t('stick.add') }}</span></button>
        <template v-for="(g, n) in groups" :key="n"><button v-for="s in g" :key="s.id" type="button" class="tray__one" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="pick(s)"><StickerFace :s="s" /><SoundIcon v-if="s.soundIcon" class="tray__note" :icon="s.soundIcon" :color="s.soundColor" /><Ic v-else-if="s.soundUrl" n="ph:music-note-fill" class="tray__note" /></button></template>
      </template>
    </ScrollLine>
    <input ref="image" type="file" hidden accept="image/png,image/jpeg,image/webp,image/gif" @change="chosen" @cancel="chosen">
    <input ref="sound" type="file" hidden accept="audio/*,video/mp4,video/webm" @change="chosen" @cancel="chosen">
  </div>
</template>
