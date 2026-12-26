<script setup lang="ts">
// Тихий график столбиками: значение — по наведению, касанию и с клавиатуры, для чтения с экрана — таблица
const props = defineProps<{ label: string, points: { key: string, name: string, /** подпись под столбиком; пусто — не подписан */ tick?: string, value: number, text: string }[], height?: number }>()
const max = computed(() => Math.max(1, ...props.points.map(p => p.value)))
const at = ref<number | null>(null)
const shown = computed(() => (at.value == null ? null : props.points[at.value] ?? null))
function step(by: number) { at.value = at.value == null ? props.points.length - 1 : clamp(at.value + by, 0, props.points.length - 1) }
/** Подсказка не выходит за края графика */
const place = computed(() => { const x = ((at.value ?? 0) + 0.5) / props.points.length; return { left: `${x * 100}%`, transform: `translateX(${x < 0.2 ? '0' : x > 0.8 ? '-100%' : '-50%'})` } })
</script>

<template>
  <figure class="bchart" :style="{ '--n': points.length, '--h': `${height ?? 120}px` }">
    <div class="bchart__plot" tabindex="0" role="img" :aria-label="shown ? `${shown.name}: ${shown.text}` : label" @keydown.left.prevent="step(-1)" @keydown.right.prevent="step(1)" @keydown.esc="at = null" @blur="at = null" @pointerleave="at = null">
      <span v-for="(p, i) in points" :key="p.key" class="bchart__col" :class="{ 'is-on': at === i }" @pointerenter="at = i" @pointerdown="at = i"><i :style="{ height: p.value ? `max(3px, ${(p.value / max) * 100}%)` : '1px' }" /></span>
      <span v-if="shown" class="bchart__tip" :style="place" aria-hidden="true"><b>{{ shown.text }}</b> {{ shown.name }}</span>
    </div>
    <div class="bchart__ticks" aria-hidden="true"><span v-for="p in points" :key="p.key">{{ p.tick }}</span></div>
    <table class="sr-only"><caption>{{ label }}</caption><tbody><tr v-for="p in points" :key="p.key"><th scope="row">{{ p.name }}</th><td>{{ p.text }}</td></tr></tbody></table>
  </figure>
</template>
