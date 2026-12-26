<script setup lang="ts">
// Политика: только то, что сервер делает на самом деле. Меняется вместе с тем, что он хранит и кого спрашивает
definePageMeta({ layout: 'bare' })
</script>

<template><LegalPage page="privacy" :parts="['none', 'kept', 'chat', 'seen', 'out', 'device', 'gone', 'ask']" /></template>
