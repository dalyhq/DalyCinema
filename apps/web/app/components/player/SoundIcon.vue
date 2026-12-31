<script setup lang="ts">
// Значок звука: смайлик на цветном круге. Ширину задаёт тот, кто его показывает
defineProps<{ icon?: string | null, color?: string | null }>()
</script>

<template><span class="snd" :data-color="color ?? 'blue'"><i>{{ icon ?? SOUND_ICONS[0] }}</i></span></template>
