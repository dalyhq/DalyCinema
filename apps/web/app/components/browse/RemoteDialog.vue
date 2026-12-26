<script setup lang="ts">
const ui = useUi()
const open = computed({ get: () => !!ui.remote, set: (o) => { if (!o) ui.remote = null } })
</script>

<template>
  <Modal v-model:open="open" :title="ui.remote?.title ? $t('remote.title', { title: ui.remote.title }) : $t('remote.devices')"><RemotePanel v-if="ui.remote" :what="ui.remote.titleId ? { ...ui.remote, titleId: ui.remote.titleId } : null" @sent="ui.remote = null" /></Modal>
</template>
