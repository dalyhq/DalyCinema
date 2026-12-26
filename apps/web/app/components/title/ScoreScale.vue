<script setup lang="ts">
// Шкала 1…10: одно касание — оценка. Стрелки водят по шкале, цифра ставит сразу (0 — десять)
const props = defineProps<{ score: number | null, name: string }>()
const emit = defineEmits<{ pick: [score: number] }>()
const cells = useTemplateRef<HTMLElement[]>('cells')
const over = ref<number | null>(null)
const shown = computed(() => over.value ?? props.score)
const at = (n: number) => cells.value?.[n - 1]
function keys(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey) return
  const now = over.value ?? props.score ?? 0
  const go = { ArrowRight: now + 1, ArrowUp: now + 1, ArrowLeft: now - 1, ArrowDown: now - 1, Home: 1, End: 10 }[e.key]
  const digit = digitScore(e.key)
  if (!go && !digit) return
  e.preventDefault()
  e.stopPropagation()
  if (digit) emit('pick', digit)
  else { over.value = clamp(go!, 1, 10); at(over.value)?.focus() }
}
defineExpose({ focus: () => at(props.score ?? 1)?.focus({ preventScroll: true }) })
</script>

<template>
  <div class="scale" @pointerleave="over = null">
    <p class="scale__word" aria-hidden="true"><b v-if="shown">{{ shown }}</b><span>{{ $t(shown ? `score.word.${shown}` : 'score.hint') }}</span></p>
    <div class="scale__row" role="radiogroup" :aria-label="$t('score.of', { title: name })" @keydown="keys" @focusout="($event.currentTarget as Element).contains($event.relatedTarget as Node) || (over = null)">
      <button v-for="n in 10" :key="n" ref="cells" type="button" role="radio" class="scale__one" :class="{ 'is-under': shown && n < shown, 'is-at': n === shown }" :aria-checked="n === score" :aria-label="`${n}. ${$t(`score.word.${n}`)}`" :tabindex="n === (score ?? 1) ? 0 : -1" @pointerenter="$event.pointerType === 'mouse' && (over = n)" @click="emit('pick', n)">{{ n }}</button>
    </div>
  </div>
</template>
