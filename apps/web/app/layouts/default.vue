<script setup lang="ts">
const inbox = useInbox()
const visible = useDocumentVisibility()
inbox.refresh()
useIntervalFn(() => { if (visible.value === 'visible') inbox.refresh() }, 60_000)
</script>

<template>
  <div class="app"><TopNav /><main id="main"><slot /></main><TabBar /><CollectDialog /><PlaylistDialog /><RemoteDialog /><GlanceSheet /><RecallDialog /></div>
</template>
