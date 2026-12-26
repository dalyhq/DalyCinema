<script setup lang="ts">
// Место карточки после «меньше такого» и «не показывать»: полка не прыгает, а вернуть можно тут же, хоть с пульта
defineProps<{ x: Advised, still?: boolean }>()
const { verdict, say } = useTaste()
</script>

<template>
  <div class="card gone" :class="still ? 'card--still' : 'card--poster'">
    <div class="card__media gone__in"><p class="gone__text" role="status">{{ $t(verdict(x) === 'less' ? 'rec.lessDone' : 'rec.hideDone') }}</p><button type="button" class="gone__back" :aria-label="$t('rec.undo', { title: x.title })" @click="say(x, null)">{{ $t('act.undo') }}</button></div>
  </div>
</template>
