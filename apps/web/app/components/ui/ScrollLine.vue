<script setup lang="ts">
// Линия, которая листается вбок: пальцем, колесом и стрелками по краям
const row = useTemplateRef<HTMLElement>('row')
defineExpose({ el: row })
/** Обычное колесо крутится вверх-вниз, а линия идёт вбок */
const wheel = (e: WheelEvent) => { if (row.value && Math.abs(e.deltaY) > Math.abs(e.deltaX)) { e.preventDefault(); row.value.scrollLeft += e.deltaY * (e.deltaMode ? 32 : 1) } }
// По стрелкам видно, что линия продолжается
const { arrivedState: edge, measure } = useScroll(row, { offset: { left: 4, right: 4 } })
useResizeObserver(row, measure)
useMutationObserver(row, measure, { childList: true })
const leaf = (to: 1 | -1) => row.value?.scrollBy({ left: to * row.value.clientWidth * 0.8, behavior: 'smooth' })
</script>

<template>
  <div class="strip">
    <div ref="row" class="strip__row" @wheel="wheel"><slot /></div>
    <button v-if="!edge.left" type="button" class="strip__leaf" tabindex="-1" aria-hidden="true" @click="leaf(-1)"><Ic n="ph:caret-left" /></button>
    <button v-if="!edge.right" type="button" class="strip__leaf strip__leaf--on" tabindex="-1" aria-hidden="true" @click="leaf(1)"><Ic n="ph:caret-right" /></button>
  </div>
</template>
