<script setup lang="ts">
// Полка целиком: сервер даёт полке строку параметров GET /api/titles
const route = useRoute()
const { t } = useI18n()
const title = computed(() => String(route.query.title ?? t('nav.catalog')))
const query = computed(() => Object.fromEntries(Object.entries(route.query).filter(([k]) => k !== 'title').map(([k, v]) => [k, String(v)])))
useHead({ title })
</script>

<template>
  <div class="page--plain">
    <div class="page__head"><h1 class="page__title">{{ title }}</h1></div>
    <CatalogGrid :query="query"><template #empty><StateBlock :title="$t('filter.nothing')" /></template></CatalogGrid>
  </div>
</template>
