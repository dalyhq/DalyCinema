<script setup lang="ts">
// Поле с замком: закреплённое не меняется при обновлении из базы
defineProps<{ label: string, on: boolean, /** откуда значение сейчас */ from?: string | null, /** сервер замков не знает */ plain?: boolean }>()
defineEmits<{ toggle: [] }>()
const id = useId()
</script>

<template>
  <div class="lockf">
    <div class="lockf__head"><label class="field__label" :for="id">{{ label }}</label><span v-if="from && !on" class="lockf__from">{{ from }}</span>
      <button v-if="!plain" type="button" class="lockf__b" :class="{ 'is-on': on }" :aria-pressed="on" :aria-label="$t('edit.lock', { name: label })" :title="$t(on ? 'edit.locked' : 'edit.unlocked')" @click="$emit('toggle')"><Ic :n="on ? 'ph:lock-simple-fill' : 'ph:lock-simple-open'" /></button></div>
    <slot :id="id" />
  </div>
</template>
