<script setup lang="ts">
const auth = useAuth()
const inbox = useInbox()
const apps = useApps()
const problem = useProblem()
const { t } = useI18n()
const doors = usePluginPages()
useHead({ title: t('nav.more') })
const links = computed(() => [
  { to: '/pick', icon: 'ph:armchair', label: t('wtw.title') },
  { to: '/notifications', icon: 'ph:bell', label: t('notice.title'), count: inbox.unread },
  { to: '/friends', icon: 'ph:users', label: t('friends.title') },
  { to: '/calendar', icon: 'ph:calendar-blank', label: t('nav.calendar') },
  ...(auth.canApprove || auth.canAsk ? [{ to: '/requests', icon: 'ph:hand-waving', label: t('nav.requests'), count: inbox.pending }] : []),
  { to: '/activity', icon: 'ph:chart-bar', label: t('nav.activity') },
  ...(auth.canDownload ? [{ to: '/downloads', icon: 'ph:download-simple', label: t('nav.downloads') }] : []),
  ...(apps.any ? [{ to: '/apps', icon: 'ph:devices', label: t('apps.title') }] : []),
  { to: '/settings', icon: 'ph:sliders-horizontal', label: t('nav.settings') },
  ...(auth.isAdmin ? [{ to: '/admin', icon: 'ph:hard-drives', label: t('nav.admin') }] : []),
])
</script>

<template>
  <div class="page--plain page--narrow">
    <div class="page__head"><span class="avatar"><Face :name="auth.me?.name ?? ''" :src="auth.me?.avatarUrl" /></span><h1 class="page__title">{{ auth.me?.name }}</h1></div>
    <div class="lines">
      <NuxtLink v-for="l in links" :key="l.to" class="line line--btn" :to="l.to"><Ic class="line__ic" :n="l.icon" /><span class="line__main"><span class="line__name">{{ l.label }}</span></span><span v-if="'count' in l && l.count" class="count">{{ l.count }}</span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink>
      <NuxtLink v-for="d in doors" :key="d.pluginId" class="line line--btn" :to="`/plugin/${d.pluginId}`"><PluginIcon :icon="d.icon" ability="pages" :size="20" /><span class="line__main"><span class="line__name">{{ d.title }}</span></span><Ic n="ph:caret-right" class="text-fg-4" /></NuxtLink>
      <button v-if="problem.can" class="line line--btn" type="button" @click="problem.open = true"><Ic class="line__ic" n="ph:bug" /><span class="line__main"><span class="line__name">{{ $t('problem.act') }}</span></span></button>
      <button class="line line--btn" type="button" @click="auth.logout()"><Ic class="line__ic" n="ph:sign-out" /><span class="line__main"><span class="line__name">{{ $t('nav.logout') }}</span></span></button>
    </div>
  </div>
</template>
