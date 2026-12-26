<script setup lang="ts">
// Источник просит войти заново
defineProps<{ note?: string | null }>()
</script>

<template><div class="notice2"><Ic n="ph:sign-in" /><div class="notice2__main"><b>{{ $t('source.asksLogin') }}</b><span class="wrap-anywhere">{{ note || $t('source.asksLoginNote') }}</span></div></div></template>
