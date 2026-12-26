<script setup lang="ts">
// Над сеткой — один ряд: «Фильтры», быстрый выбор и метки выбранного. Под ним тихая строка: сколько нашлось и в каком порядке
defineProps<{ chips?: FilterChip[], total?: string, plain?: boolean }>()
defineEmits<{ open: [], clear: [] }>()
</script>

<template>
  <div class="fbar scroll-x">
    <slot name="lead" />
    <button v-if="!plain" type="button" class="select" aria-haspopup="dialog" @click="$emit('open')"><Ic n="ph:sliders-horizontal" class="fbar__ic" />{{ $t('cat.filters') }}</button>
    <slot name="quick" />
    <template v-if="chips?.length">
      <button v-for="c in chips" :key="c.key" type="button" class="chip chip--on" :aria-label="$t('cat.drop', { name: [c.what, c.label].filter(Boolean).join(': ') })" @click="c.drop()">{{ c.label }}<Ic n="ph:x" /></button>
      <button type="button" class="btn btn--text" @click="$emit('clear')">{{ $t('filter.reset') }}</button>
    </template>
  </div>
  <div class="fsum">
    <span class="fsum__n" role="status">{{ total }}</span>
    <slot />
    <div class="fsum__end"><slot name="end" /></div>
  </div>
</template>
