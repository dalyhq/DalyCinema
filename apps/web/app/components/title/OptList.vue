<script setup lang="ts" generic="V extends string">
// Один выбор из списка: озвучка, субтитры, версия, качество
defineProps<{ label: string, options: { id: V, name: string, meta?: string[], tag?: string | null }[], sheet?: boolean }>()
const model = defineModel<V>()
</script>

<template>
  <div class="opts" :class="{ 'opts--sheet': sheet }" role="radiogroup" :aria-label="label">
    <button v-for="o in options" :key="o.id" class="opt" :class="{ 'is-selected': o.id === model }" type="button" role="radio" :aria-checked="o.id === model" @click="model = o.id">
      <span class="opt__main"><span class="opt__name">{{ o.name }}<span v-if="o.tag" class="tag">{{ o.tag }}</span></span><span v-if="o.meta?.length" class="opt__meta"><Dots :parts="o.meta" /></span></span>
      <span class="opt__check"><Ic v-if="o.id === model" n="ph:check" /></span>
    </button>
  </div>
</template>
