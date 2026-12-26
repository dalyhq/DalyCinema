<script setup lang="ts">
const route = useRoute()
const id = String((route.params as { id: string }).id)
const name = ref('')
useHead({ title: () => name.value })
</script>

<template><div class="page--plain"><div class="page__head"><h1 class="page__title">{{ name }}</h1></div><PluginPageView :id="id" @title="t => name = t" /></div></template>
