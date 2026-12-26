<script setup lang="ts">
// Своя оценка — одно окошко на весь сайт: у кнопки на компьютере, лист снизу на телефоне
const ui = useUi()
const route = useRoute()
const { setScore } = useMarks()
const box = useTemplateRef<HTMLElement>('box')
const scale = useTemplateRef('scale')
const pos = ref<Record<string, string>>({})
let back: HTMLElement | null = null
const now = computed(() => (ui.scoring ? ui.score(ui.scoring.title) : null))
const said = computed(() => !!ui.scoring && (!!now.value || ui.liked(ui.scoring.title) !== 0))

function close() { ui.scoring = null; back?.focus({ preventScroll: true }); back = null }
function pick(n: number | null) { const { title } = ui.scoring!; close(); setScore(title, n) }
watch(() => ui.scoring, async (s) => {
  if (!s) return
  back = document.activeElement as HTMLElement | null
  pos.value = { visibility: 'hidden' }
  await nextTick()
  const el = box.value
  if (!el) return
  const r = s.anchor
  const { offsetWidth: w, offsetHeight: h } = el
  pos.value = innerWidth < 700
    ? {}
    : r
      ? { left: `${clamp(r.left, 12, innerWidth - w - 12)}px`, top: `${clamp(r.bottom + 8 + h > innerHeight ? r.top - h - 8 : r.bottom + 8, 12, innerHeight - h - 12)}px` }
      : { left: `${(innerWidth - w) / 2}px`, top: `${(innerHeight - h) / 2}px` }
  await nextTick()
  scale.value?.focus()
})
watch(() => route.fullPath, () => { ui.scoring = null })
useEventListener(window, 'resize', () => { ui.scoring = null })
function keys(e: KeyboardEvent) {
  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); return }
  if (e.key !== 'Tab') return
  const all = [...box.value!.querySelectorAll<HTMLElement>('button:not([tabindex="-1"])')].filter(b => b.offsetParent)
  const i = all.indexOf(document.activeElement as HTMLElement)
  e.preventDefault()
  all[(i + (e.shiftKey ? -1 : 1) + all.length) % all.length]?.focus()
}
</script>

<template>
  <div v-if="ui.scoring" class="menu-layer" @keydown="keys">
    <div class="menu-layer__back" @click="close" />
    <div ref="box" class="menu menu--score" role="dialog" aria-modal="true" :aria-label="$t('score.of', { title: ui.scoring.title.title })" :style="pos">
      <p class="menu__title">{{ ui.scoring.title.title }}</p>
      <ScoreScale ref="scale" :score="now" :name="ui.scoring.title.title" @pick="pick" />
      <button v-if="said" class="menu__item" type="button" @click="pick(null)"><Ic n="ph:x" /><span>{{ $t('score.clear') }}</span></button>
      <button class="menu__item menu__cancel only-phone" type="button" @click="close">{{ $t('act.cancel') }}</button>
    </div>
  </div>
</template>
