<script setup lang="ts">
// Картинка проявляется, когда загрузилась: сервер скачивает её при первом показе, и до того на её месте тихий фон
const props = defineProps<{ src?: string }>()
const el = useTemplateRef<HTMLImageElement>('el')
const ready = ref(false)
// Уже лежит в браузере — показываем сразу, без проявления
onMounted(() => { ready.value = !!el.value?.complete && el.value.naturalWidth > 0 })
watch(() => props.src, () => { ready.value = false })
</script>

<template><img ref="el" :src="src" alt="" :class="{ 'is-waiting': !ready }" decoding="async" referrerpolicy="no-referrer" @load="ready = true"></template>
