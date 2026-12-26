<script setup lang="ts">
import type { PlayTarget } from '~/api/types'
// Раскрытая карточка. popover кладёт её поверх всего, и полка с прокруткой её не режет, а в разметке она остаётся внутри
// карточки: наведение и порядок Tab — общие
defineProps<{ x: Advised, target?: PlayTarget }>()
const emit = defineEmits<{ close: [], go: [], menu: [] }>()
const ui = useUi()
const route = useRoute()
const box = useTemplateRef<HTMLElement>('box')
const EDGE = 12
const at = ref<Record<string, string>>({})
function place() {
  const el = box.value
  const media = el?.closest('.card')?.querySelector('.card__media')
  if (!el || !media) return
  const r = media.getBoundingClientRect()
  const w = clamp(r.width * 1.3, 340, 400)
  el.style.width = `${w}px`
  const h = el.offsetHeight
  const left = clamp(r.left + r.width / 2 - w / 2, EDGE, innerWidth - w - EDGE)
  const top = clamp(r.top + r.height / 2 - h / 2, EDGE, Math.max(EDGE, innerHeight - h - EDGE))
  at.value = { 'width': `${w}px`, 'left': `${left}px`, 'top': `${top}px`, 'transform-origin': `${r.left + r.width / 2 - left}px ${r.top + r.height / 2 - top}px` }
}
onMounted(() => { box.value?.showPopover?.(); place() })
// Карточка осталась под курсором, но уехала: раскрытой её на старом месте быть не должно
useEventListener(window, 'scroll', () => emit('close'), { capture: true, passive: true })
useEventListener(window, 'resize', () => emit('close'))
watch([() => ui.menu, () => route.fullPath], () => emit('close'))
</script>

<template>
  <div ref="box" class="glance" popover="manual" role="group" :aria-label="$t('glance.of', { title: x.title })" :style="at"><GlanceBody :x="x" :target="target" @loaded="place" @go="$emit('go')" @menu="$emit('menu')" /></div>
</template>
