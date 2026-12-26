<script setup lang="ts">
import type { PluginAbility } from '~/api/types'
// Что плагин умеет: знак и обычные слова
defineProps<{ provides: PluginAbility[] }>()
</script>

<template><ul class="can"><li v-for="a in provides" :key="a"><Ic :n="signOf(a)" /><span>{{ $t(`plugin.can.${a}`) }}</span></li></ul></template>
