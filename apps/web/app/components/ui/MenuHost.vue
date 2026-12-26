<script setup lang="ts">
import type { MenuItem } from '~/stores/ui'
const ui = useUi()
const route = useRoute()
const box = useTemplateRef<HTMLElement>('box')
const pos = ref<Record<string, string>>({})
let back: HTMLElement | null = null

function close() { ui.menu = null; back?.focus({ preventScroll: true }); back = null }
/** Фокус возвращается туда, откуда открыли меню: иначе с клавиатуры и пульта место теряется */
function run(i: MenuItem) { close(); i.act() }
watch(() => ui.menu, async (m) => {
  if (!m) return
  back = document.activeElement as HTMLElement | null
  pos.value = { visibility: 'hidden' }
  await nextTick()
  const el = box.value
  if (!el) return
  if (innerWidth >= 700 && m.anchor) {
    const { offsetWidth: w, offsetHeight: h } = el
    const r = m.anchor
    pos.value = {
      left: `${clamp(r.right - w, 12, innerWidth - w - 12)}px`,
      top: `${clamp(r.bottom + 8 + h > innerHeight ? Math.min(r.top - h - 8, innerHeight - h - 12) : r.bottom + 8, 12, innerHeight - h - 12)}px`,
    }
  }
  else pos.value = {}
  await nextTick()
  el.querySelector<HTMLElement>('.menu__item')?.focus()
})
watch(() => route.fullPath, () => { ui.menu = null })
function keys(e: KeyboardEvent) {
  if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); close(); return }
  // Enter ещё держат после долгого нажатия: первый пункт сам не срабатывает
  if (e.key === 'Enter' && e.repeat) { e.preventDefault(); return }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
  e.preventDefault()
  const items = [...box.value!.querySelectorAll<HTMLElement>('.menu__item')]
  const i = items.indexOf(document.activeElement as HTMLElement)
  items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus()
}
useEventListener(window, 'resize', () => { ui.menu = null })
</script>

<template>
  <div v-if="ui.menu" class="menu-layer" @keydown="keys">
    <div class="menu-layer__back" @click="close" @contextmenu.prevent="close" />
    <div ref="box" class="menu" role="menu" :aria-label="ui.menu.title" :style="pos">
      <p class="menu__title">{{ ui.menu.title }}</p>
      <button v-for="i in ui.menu.items" :key="i.label" class="menu__item" :class="{ 'text-danger': i.danger }" type="button" role="menuitem" :aria-current="i.on || undefined" @click="run(i)"><PluginIcon v-if="i.plugin" class="-mx-px" :icon="i.plugin.icon" :ability="i.plugin.ability" :size="20" /><Ic v-else :n="i.icon" /><span>{{ i.label }}</span><span v-if="i.count" class="count">{{ i.count }}</span><Ic v-if="i.on" n="ph:check" class="menu__on" /></button>
      <button class="menu__item menu__cancel only-phone" type="button" @click="close">{{ $t('act.cancel') }}</button>
    </div>
  </div>
</template>
