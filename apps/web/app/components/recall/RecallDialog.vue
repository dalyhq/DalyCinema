<script setup lang="ts">
// Окно одно на весь сайт: его открывают и страница тайтла, и меню карточки
const ui = useUi()
const route = useRoute()
const open = computed({ get: () => !!ui.recalling, set: (o) => { if (!o) ui.recalling = null } })
watch(() => route.fullPath, () => { ui.recalling = null })
</script>

<template>
  <Modal v-model:open="open" :title="ui.recalling?.title ?? ''"><RecallBody v-if="ui.recalling" :title-id="ui.recalling.titleId" /></Modal>
</template>
