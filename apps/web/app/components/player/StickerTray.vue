<script setup lang="ts">
import type { Sticker } from '~/api/types'
import type { Stickers } from '~/composables/useStickers'
// Чем кидаться: свои мемы, примерка и эмодзи одной лентой. Нажать и ткнуть в кадр или сразу перетащить
const props = defineProps<{ stickers: Stickers }>()
const { open, armed, gifs, own, props: drawn, emoji, busy, grow, pick, add, voice, mute, drop } = props.stickers
const { access, kind, q, found, state, load, again } = gifs
const TABS = [null, 'gifs', 'stickers'] as const
const row = useTemplateRef<HTMLElement>('row')
// Ряд домотали почти до конца — берём ещё
useInfiniteScroll(row, load, { direction: 'right', distance: 600, canLoadMore: () => !!kind.value && state.value === 'idle' })
/** Колесо мыши листает ряд вбок */
const wheel = (e: WheelEvent) => { if (row.value && Math.abs(e.deltaY) > Math.abs(e.deltaX)) { e.preventDefault(); row.value.scrollLeft += e.deltaY } }
watch(() => [kind.value, q.value], () => { if (row.value) row.value.scrollLeft = 0 })
const image = useTemplateRef<HTMLInputElement>('image')
const sound = useTemplateRef<HTMLInputElement>('sound')
const take = (e: Event) => { const el = e.target as HTMLInputElement; const f = el.files?.[0]; el.value = ''; return f }
const groups = computed(() => [own.value, drawn.value, emoji])
/** Палец не держит плитку: дальше его ведёт слой на кадре */
let from: { s: Sticker, x: number, y: number } | null = null
function down(e: PointerEvent, s: Sticker) { (e.target as Element).releasePointerCapture?.(e.pointerId); from = { s, x: e.clientX, y: e.clientY } }
useEventListener(window, 'pointermove', (e: PointerEvent) => { if (from && Math.hypot(e.clientX - from.x, e.clientY - from.y) > 12) { armed.value = from.s; from = null } })
useEventListener(window, ['pointerup', 'pointercancel'], () => { from = null })
useEventListener(window, 'paste', (e: ClipboardEvent) => { const f = [...e.clipboardData?.files ?? []].find(f => f.type.startsWith('image/')); if (f) { e.preventDefault(); add(f) } })
</script>

<template>
  <div class="tray" role="group" :aria-label="$t('stick.title')">
    <div class="tray__top">
      <div v-if="access" class="tray__tabs" role="tablist" :aria-label="$t('stick.title')"><button v-for="k in TABS" :key="k ?? 'own'" type="button" role="tab" :aria-selected="kind === k" @click="kind = k">{{ $t(`stick.tab.${k ?? 'own'}`) }}</button></div>
      <!-- Надпись в поле — условие KLIPY, поэтому не переводится -->
      <input v-if="kind" v-model="q" class="input input--sm tray__find" type="search" maxlength="80" enterkeyhint="search" autocomplete="off" placeholder="Search KLIPY" :aria-label="$t('stick.find')" @keydown.esc.stop="($event.target as HTMLElement).blur()">
      <p v-else class="tray__hint" role="status">{{ $t(armed ? 'stick.aim' : 'stick.pick') }}</p>
      <template v-if="armed">
        <template v-if="armed.mine">
          <button type="button" class="btn btn--text" :disabled="busy" @click="armed.soundUrl ? mute(armed) : sound?.click()"><Ic :n="armed.soundUrl ? 'ph:speaker-slash' : 'ph:music-note'" /><span>{{ $t(armed.soundUrl ? 'stick.mute' : 'stick.voice') }}</span></button>
          <button type="button" class="icon-btn" :disabled="busy" :aria-label="$t('stick.remove')" :title="$t('stick.remove')" @click="drop(armed)"><Ic n="ph:trash" /></button>
        </template>
        <button type="button" class="icon-btn" :aria-label="$t('stick.smaller')" :title="$t('stick.smaller')" @click="grow(1 / 1.25)"><Ic n="ph:minus" /></button>
        <button type="button" class="icon-btn" :aria-label="$t('stick.bigger')" :title="$t('stick.bigger')" @click="grow(1.25)"><Ic n="ph:plus" /></button>
      </template>
      <button type="button" class="icon-btn" :aria-label="$t('act.close')" @click="open = false"><Ic n="ph:x" /></button>
    </div>
    <div v-if="kind" ref="row" class="tray__row tray__row--gifs" @wheel="wheel">
      <button v-for="g in found" :key="g.slug" type="button" class="tray__one" :aria-pressed="armed?.id === g.id" :aria-label="g.name || $t('stick.gif')" :title="g.name" @pointerdown="down($event, g)" @click="pick(g)"><img class="stick" :class="{ 'is-cut': kind === 'stickers' }" :src="g.thumb" :style="{ aspectRatio: `${g.width} / ${g.height}` }" alt="" loading="lazy" referrerpolicy="no-referrer" draggable="false"></button>
      <Ic v-if="state === 'busy'" n="ph:circle-notch" class="spin" />
      <p v-else-if="state !== 'idle'" class="tray__say" role="status">{{ $t(`stick.${state}`) }}<button v-if="state === 'failed'" type="button" class="btn btn--text" @click="found.length ? load() : again()">{{ $t('act.retry') }}</button></p>
      <p v-else-if="!found.length" class="tray__say" role="status">{{ $t('stick.none') }}</p>
    </div>
    <div v-else class="tray__row">
      <button type="button" class="tray__one tray__add" :disabled="busy" @click="image?.click()"><Ic :n="busy ? 'ph:circle-notch' : 'ph:image-square'" :class="{ spin: busy }" /><span>{{ $t('stick.add') }}</span></button>
      <template v-for="(g, n) in groups" :key="n"><button v-for="s in g" :key="s.id" type="button" class="tray__one" :aria-pressed="armed?.id === s.id" :title="s.by && !s.mine ? `${s.name} · ${s.by}` : s.name" @pointerdown="down($event, s)" @click="pick(s)"><StickerFace :s="s" /><Ic v-if="s.soundUrl" n="ph:music-note-fill" class="tray__note" /></button></template>
    </div>
    <input ref="image" type="file" hidden accept="image/png,image/jpeg,image/webp,image/gif" @change="(e) => { const f = take(e); if (f) add(f) }">
    <input ref="sound" type="file" hidden accept="audio/*,video/mp4,video/webm" @change="(e) => { const f = take(e); if (f && armed) voice(armed, f) }">
  </div>
</template>
