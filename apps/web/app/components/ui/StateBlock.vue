<script setup lang="ts">
defineProps<{ /** о чём раздел; без него — знак сайта */ icon?: string, title: string, text?: string, center?: boolean }>()
</script>

<template>
  <div class="state" :class="{ 'state--center': center }">
    <Ic v-if="icon" :n="icon" class="state__ic" /><Glyph v-else class="state__glyph" />
    <h2 class="state__title">{{ title }}</h2>
    <p v-if="text" class="state__text">{{ text }}</p>
    <div v-if="$slots.default" class="state__actions"><slot /></div>
  </div>
</template>
