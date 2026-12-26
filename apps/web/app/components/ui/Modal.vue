<script setup lang="ts">
import { DialogClose, DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'
defineProps<{ title: string, wide?: boolean, /** высота не зависит от содержимого: список растёт, а окно стоит */ still?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay class="dlg-back" />
      <DialogContent class="dlg" :class="{ 'dlg--wide': wide, 'dlg--still': still }" :aria-describedby="undefined">
        <div class="dlg__head">
          <DialogTitle class="dlg__title">{{ title }}</DialogTitle>
          <DialogClose class="icon-btn" :aria-label="$t('act.close')"><Ic n="ph:x" /></DialogClose>
        </div>
        <slot />
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
