<script setup lang="ts">
import { CheckboxIndicator, CheckboxRoot } from 'reka-ui'
defineProps<{ label: string }>()
const model = defineModel<boolean>({ required: true })
</script>

<template><CheckboxRoot v-model="model" class="check" :aria-label="label"><CheckboxIndicator><Ic n="ph:check-bold" /></CheckboxIndicator></CheckboxRoot></template>
