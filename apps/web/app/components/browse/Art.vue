<script setup lang="ts">
// Картинка с размером под плотность экрана; нет картинки или не загрузилась — название на тёмном
const props = defineProps<{ src?: string | null, w: number, title: string, eager?: boolean }>()
const broken = ref(false)
watch(() => props.src, () => { broken.value = false })
</script>

<template>
  <FadeImg v-if="src && !broken" :src="imgUrl(src, w)" :srcset="imgSet(src, w)" :loading="eager ? 'eager' : 'lazy'" @error="broken = true" />
  <span v-else class="noart"><Glyph /><span>{{ title }}</span></span>
</template>
