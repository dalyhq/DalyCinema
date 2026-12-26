<script setup lang="ts">
defineProps<{ code: string }>()
defineEmits<{ copy: [text: string] }>()
</script>

<template><div class="steps2__code"><pre class="codeline" tabindex="0">{{ code }}</pre><button type="button" class="icon-btn" :aria-label="$t('inv.copy')" @click="$emit('copy', code)"><Ic n="ph:copy" /></button></div></template>
