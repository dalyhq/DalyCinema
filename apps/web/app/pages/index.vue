<script setup lang="ts">
import type { Explore, Home } from '~/api/types'
import { api } from '~/api/client'
const { data: home, error, pending: homePending, reload } = useLoad(() => api.get<Home>('/home', { section: 'all' }))
const { data: explore, pending: explorePending } = useLoad(() => api.get<Explore>('/explore', { section: 'all' }))
const { rows: own, settled } = useOwnRows('home')
useHead({ title: '' })
// Обе половины появляются вместе, но отставшую долго не ждём: одна не должна прятать другую
const late = ref(false)
const timer = setTimeout(() => { late.value = true }, 2500)
onScopeDispose(() => clearTimeout(timer))
// Новый человек сначала знакомится. Главная уже на экране — её не отбираем
const { needed } = useMeet()
const meeting = ref(true)
needed().then((yes) => { if (yes && !late.value) navigateTo('/welcome', { replace: true }); else meeting.value = false })
const ready = computed(() => (!homePending.value && !explorePending.value && settled.value && !meeting.value) || (late.value && !!(home.value || explore.value)))
const spotlight = computed(() => (explore.value?.spotlight.length ? explore.value.spotlight : home.value?.spotlight ?? []))
const auth = useAuth()
const ui = useUi()
const rows = computed(() => arrangeRows(mixShelves(explore.value, home.value, own.value), auth.prefs.home, ui.watched))
</script>

<template>
  <div class="page page--home">
    <PhoneHead />
    <div v-if="!ready" aria-busy="true">
      <div class="spot"><div class="spot__body"><div class="sk h-4 w-60" /><div class="sk mt-4 h-16 w-96 max-w-full" /><div class="sk mt-6 h-12 w-48" /></div></div>
      <div class="below"><div class="row scroll-x"><div v-for="n in 5" :key="n" class="card card--still card--continue"><div class="sk aspect-video" /></div></div></div>
    </div>
    <template v-else-if="spotlight.length || rows.length || explore?.shelves.length">
      <Spotlight v-if="spotlight.length" :items="spotlight" />
      <div :class="spotlight.length ? 'below' : 'pt-28 pb-24'">
        <HomeShelves :shelves="rows" first><RecapInvite v-if="home?.recap" :r="home.recap" /></HomeShelves>
        <div class="px-(--pad) pt-10"><ExploreOff :off="explore?.enabled === false && auth.catalogsOn" /><NuxtLink class="btn btn--text -ml-2.5" to="/settings/home"><Ic n="ph:sliders-horizontal" />{{ $t('home.tune') }}</NuxtLink><NuxtLink class="btn btn--text" to="/settings/taste"><Ic n="ph:thumbs-up" />{{ $t('settings.part.taste') }}</NuxtLink></div>
      </div>
    </template>
    <div v-else-if="error" class="page--plain"><ErrorBlock :error="error" @retry="reload" /></div>
    <div v-else class="page--plain pt-32"><EmptyLibrary /><ExploreOff :off="explore?.enabled === false && auth.catalogsOn" /></div>
  </div>
</template>
