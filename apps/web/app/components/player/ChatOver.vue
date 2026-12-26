<script setup lang="ts">
import type { Together } from '~/composables/useTogether'
// Чат поверх видео: новые сообщения и реакции на несколько секунд, пока панель закрыта
defineProps<{ together: Together, lines: boolean }>()
</script>

<template>
  <div class="said" aria-live="polite">
    <TransitionGroup v-if="lines" name="said"><p v-for="m in together.latest.value" :key="m.id" class="said__line"><b>{{ m.name }}</b> {{ m.text }}</p></TransitionGroup>
  </div>
  <div class="faces" aria-hidden="true"><span v-for="f in together.faces.value" :key="f.id" class="faces__one" :style="{ right: `${f.shift}px` }"><span class="faces__emoji">{{ f.emoji }}</span><small>{{ f.name }}</small></span></div>
</template>
