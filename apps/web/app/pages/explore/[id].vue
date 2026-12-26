<script setup lang="ts">
import type { Section } from '~/api/types'
// Полка витрины целиком или всё от одной студии
const route = useRoute()
const id = route.params.id as string
const section = (['movies', 'series', 'anime'].find(s => s === route.query.section) ?? 'all') as Section
const title = ref('')
const failed = ref(false)
useHead({ title })
</script>

<template>
  <div class="page--plain">
    <div v-if="title || !failed" class="page__head"><h1 class="page__title">{{ title }}<span v-if="!title" class="sk inline-block h-9 w-56" /></h1></div>
    <ExploreCatalog :id="id" :section="section" @page="title = $event.title; failed = false" @fail="failed = true" />
  </div>
</template>
