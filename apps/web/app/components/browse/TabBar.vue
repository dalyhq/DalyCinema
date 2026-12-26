<script setup lang="ts">
const route = useRoute()
const { t } = useI18n()
const inbox = useInbox()
const CATALOG = ['/movies', '/series', '/anime']
const tabs = computed(() => [
  { to: '/', label: t('nav.home'), icon: 'ph:house', on: 'ph:house-fill', active: route.path === '/' },
  { to: '/search', label: t('nav.search'), icon: 'ph:magnifying-glass', on: 'ph:magnifying-glass-fill', active: route.path === '/search' },
  { to: '/movies', label: t('nav.catalog'), icon: 'ph:books', on: 'ph:books-fill', active: CATALOG.includes(route.path) },
  { to: '/list', label: t('nav.list'), icon: 'ph:bookmark-simple', on: 'ph:bookmark-simple-fill', active: route.path === '/list' || /^\/(collection|playlist)\//.test(route.path) },
  { to: '/more', label: t('nav.more'), icon: 'ph:user-circle', on: 'ph:user-circle-fill', active: ['/more', '/pick', '/activity', '/downloads', '/calendar', '/requests', '/notifications'].includes(route.path) || /^\/(admin|settings|friends)/.test(route.path) },
])
</script>

<template>
  <nav class="tabbar" :aria-label="$t('nav.sections')"><div class="tabbar__row">
    <NuxtLink v-for="i in tabs" :key="i.to" class="tabbar__item" :class="{ 'is-active': i.active }" :to="i.to" :aria-current="i.active ? 'page' : undefined"><Ic :n="i.active ? i.on : i.icon" :class="{ 'has-dot': i.to === '/more' && inbox.unread }" /><span>{{ i.label }}</span></NuxtLink>
  </div></nav>
</template>
