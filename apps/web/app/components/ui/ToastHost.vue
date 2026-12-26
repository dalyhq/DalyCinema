<script setup lang="ts">
const ui = useUi()
</script>

<template>
  <div class="toasts" role="status" aria-live="polite">
    <div v-for="t in ui.toasts" :key="t.id" class="toast" :class="{ 'toast--long': t.long }">
      <span>{{ t.text }}</span>
      <button v-if="t.secondary" type="button" class="toast__btn toast__btn--quiet" @click="ui.dismiss(t.id)">{{ t.secondary }}</button>
      <button v-if="t.action" type="button" class="toast__btn" @click="t.onAction?.(); ui.dismiss(t.id)">{{ t.action }}</button>
    </div>
  </div>
</template>
