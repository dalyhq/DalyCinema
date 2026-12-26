<script setup lang="ts">
// Описание в несколько строк; «Ещё» — только когда текст не поместился
defineProps<{ text: string }>()
const el = ref<HTMLElement>()
const open = ref(false)
const cut = ref(false)
useResizeObserver(el, () => { if (!open.value && el.value) cut.value = el.value.scrollHeight > el.value.clientHeight + 2 })
</script>

<template>
  <div class="hero__about">
    <p ref="el" class="hero__overview" :class="{ 'is-open': open }">{{ text }}</p>
    <button v-if="cut" type="button" class="hero__more" :aria-expanded="open" @click="open = !open">{{ $t(open ? 'act.collapse' : 'act.expand') }}</button>
  </div>
</template>
