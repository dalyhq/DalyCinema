<script setup lang="ts">
import { SwitchRoot } from 'reka-ui'
defineProps<{ label: string }>()
const model = defineModel<boolean>({ required: true })
</script>

<template><SwitchRoot v-model="model" class="switch" :aria-label="label" /></template>
