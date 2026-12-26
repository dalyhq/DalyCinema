<script setup lang="ts">
// Значок плагина или источника. Своего нет — спокойный знак того, что он умеет. Чужая картинка — только через <img>
const props = withDefaults(defineProps<{ icon?: string | null, /** возможность плагина или вид своего источника: indexer, metadata, rss, tmdb… */ ability?: string | null, size?: 20 | 32 | 48 | 72 }>(), { size: 32 })
const broken = ref(false)
watch(() => props.icon, () => { broken.value = false })
const url = computed(() => (broken.value ? null : ownImage(props.icon)))
/** Совсем мелкий знак стоит в строке текста: плитка вокруг него — лишний шум */
const bare = computed(() => props.size === 20 && !url.value)
const style = computed(() => ({ width: `${props.size}px`, height: `${props.size}px`, borderRadius: `${Math.round(props.size * 0.22)}px`, fontSize: `${bare.value ? 18 : Math.round(props.size * 0.5)}px` }))
</script>

<template><span class="inline-grid flex-none place-items-center overflow-hidden text-fg-2" :class="{ 'bg-ink-3': !bare && !url }" :style="style" aria-hidden="true"><img v-if="url" :src="url" alt="" class="size-full object-contain" @error="broken = true"><Ic v-else :n="signOf(ability)" /></span></template>
