<script setup lang="ts">
import type { DubMark } from '~/api/types'
// Озвучка своей студии: закрашенный микрофон — на сервере, контурный — пока только в раздачах
const props = defineProps<{ dub: DubMark }>()
const { t } = useI18n()
const said = computed(() => t(props.dub.here ? 'dubs.here' : 'dubs.release', { studio: props.dub.studio }))
</script>

<template><span class="dubm" :class="{ 'is-here': dub.here }" role="img" :aria-label="said" :title="said"><Ic :n="dub.here ? 'ph:microphone-fill' : 'ph:microphone'" />{{ dub.studio }}</span></template>
