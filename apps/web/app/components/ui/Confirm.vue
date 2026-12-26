<script setup lang="ts">
defineProps<{ title: string, text?: string, action: string, busy?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
defineEmits<{ confirm: [] }>()
</script>

<template>
  <Modal v-model:open="open" :title="title">
    <p v-if="text" class="state__text">{{ text }}</p>
    <slot />
    <div class="form__actions mt-6">
      <button type="button" class="btn btn--danger" :disabled="busy" @click="$emit('confirm')">{{ action }}</button>
      <button type="button" class="btn btn--text" @click="open = false">{{ $t('act.cancel') }}</button>
    </div>
  </Modal>
</template>
