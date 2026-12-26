<script setup lang="ts">
const auth = useAuth()
const route = useRoute()
const { sections, profileMenu } = useNav()
const { y } = useWindowScroll()

// ⌘K и «/» открывают поиск откуда угодно, кроме полей ввода
useEventListener(window, 'keydown', (e: KeyboardEvent) => {
  const typing = (e.target as Element).closest?.('input, textarea, [contenteditable]')
  if ((e.code === 'KeyK' && !route.path.startsWith('/admin') && (e.metaKey || e.ctrlKey)) || ((e.key === '/' || (e.code === 'Slash' && !e.shiftKey)) && !typing && !e.metaKey && !e.ctrlKey)) {
    e.preventDefault()
    if (route.path === '/search') document.querySelector<HTMLInputElement>('.search-page__input')?.focus()
    else navigateTo('/search')
  }
})
</script>

<template>
  <header class="topnav" :class="{ 'is-solid': y > 40 }">
    <Logo />
    <nav class="topnav__links" :aria-label="$t('nav.sections')">
      <NuxtLink v-for="s in sections" :key="s.to" :to="s.to" :class="{ 'is-active': route.path === s.to }" :aria-current="route.path === s.to ? 'page' : undefined">{{ s.label }}</NuxtLink>
    </nav>
    <div class="topnav__end">
      <NuxtLink class="search-btn" to="/search" aria-keyshortcuts="/ Meta+K"><Ic n="ph:magnifying-glass" /><span>{{ $t('nav.search') }}</span><kbd>/</kbd></NuxtLink>
      <NuxtLink v-if="auth.canDownload" class="icon-btn" to="/downloads" :aria-label="$t('nav.downloads')"><Ic n="ph:download-simple" /></NuxtLink>
      <NoticeBell />
      <button class="avatar" type="button" :aria-label="$t('nav.profile', { name: auth.me?.name })" aria-haspopup="menu" @click="profileMenu($event.currentTarget as Element)"><Face :name="auth.me?.name ?? ''" :src="auth.me?.avatarUrl" /></button>
    </div>
  </header>
</template>
