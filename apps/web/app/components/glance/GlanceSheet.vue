<script setup lang="ts">
// То же для пальца: лист один на весь сайт, открывается долгим касанием карточки
const ui = useUi()
const route = useRoute()
const open = computed({ get: () => !!ui.glance, set: (v) => { if (!v) ui.glance = null } })
watch(() => route.fullPath, () => { ui.glance = null })
function menu() { const g = ui.glance; ui.glance = null; nextTick(() => g?.menu()) }
</script>

<template>
  <Modal v-model:open="open" :title="ui.glance?.x.title ?? ''"><div v-if="ui.glance" class="glance--sheet"><GlanceBody :x="ui.glance.x" :target="ui.glance.target" named @go="ui.glance?.opened?.()" @menu="menu" /></div></Modal>
</template>
