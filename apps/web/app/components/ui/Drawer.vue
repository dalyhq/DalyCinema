<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'
// Боковая панель на компьютере, лист снизу на телефоне. foot — кнопки, которые видны всегда
defineProps<{ title: string, wide?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay class="dlg-back dlg-back--light" />
      <DialogContent class="drawer" :class="{ 'drawer--wide': wide }" :aria-describedby="undefined">
        <div class="drawer__head"><DialogTitle class="dlg__title">{{ title }}</DialogTitle><slot name="head" /><DialogClose class="icon-btn" :aria-label="$t('act.close')"><Ic n="ph:x" /></DialogClose></div>
        <div class="drawer__body"><slot /></div>
        <div v-if="$slots.foot" class="drawer__foot"><slot name="foot" /></div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
