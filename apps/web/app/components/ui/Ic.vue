<script setup lang="ts">
// Имена иконок пишутся целиком («ph:play-fill»): по ним сборка находит, что положить внутрь
defineProps<{ n: string }>()
</script>

<template><i class="ic" aria-hidden="true"><Icon :name="n" mode="svg" /></i></template>
