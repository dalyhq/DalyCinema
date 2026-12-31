<script setup lang="ts">
import { SetAudio, SetDevices, SetHome, SetLook, SetMe, SetNotices, SetPlayback, SetPlugins, SetTaste } from '#components'
const { t } = useI18n()
const route = useRoute()
const wide = useMediaQuery('(min-width: 900px)')
const asked = computed(() => SETTINGS_PARTS.find(p => p === route.params.part))
/** На телефоне сперва список разделов, на компьютере он всегда рядом */
const part = computed(() => asked.value ?? (wide.value ? 'playback' : null))
const VIEWS = { playback: SetPlayback, audio: SetAudio, home: SetHome, taste: SetTaste, look: SetLook, devices: SetDevices, notices: SetNotices, plugins: SetPlugins, me: SetMe }
useHead({ title: () => (part.value ? t(`settings.part.${part.value}`) : t('nav.settings')) })
const q = ref('')
const auth = useAuth()
const apps = useApps()
/** Чего на этом сервере нет, то и не ищется */
const here = (r: SettingRow) => (r.id === 'apps' ? apps.any : r.id === 'password' ? !!auth.me?.login : r.id === 'computers' ? auth.downloadsOn : r.id === 'problem' ? !!auth.me?.problems : r.id === 'delete' ? auth.me?.canDelete !== undefined : true)
const rows = computed(() => SETTINGS_ROWS.filter(here).map(r => ({ ...r, label: t(r.name), where: t(`settings.part.${r.part}`) })))
const found = computed(() => findSettings(rows.value, q.value))
async function open(r: SettingRow) {
  q.value = ''
  await navigateTo(`/settings/${r.part}#set-${r.id}`)
  show()
}
/** Находка подсвечивается: на длинной странице иначе её не видно */
async function show() {
  const id = route.hash.slice(1)
  if (!id) return
  await nextTick()
  // Списки раздела приезжают с сервера и сдвигают строку
  await until(() => document.getElementById(id)).toBeTruthy({ timeout: 1500 }).catch(() => {})
  const el = document.getElementById(id)
  el?.scrollIntoView({ block: 'center' })
  el?.classList.add('is-found')
  setTimeout(() => el?.classList.remove('is-found'), 2000)
}
onMounted(show)
watch(part, () => { if (!route.hash) scrollTo({ top: 0 }) })
</script>

<template>
  <div class="page--plain setts" :class="{ 'has-part': asked }">
    <div class="page__head"><NuxtLink v-if="asked" class="icon-btn -ml-3 setts__back" to="/settings" :aria-label="$t('nav.settings')"><Ic n="ph:caret-left" /></NuxtLink><h1 class="page__title"><span class="setts__all">{{ $t('nav.settings') }}</span><span v-if="part" class="setts__one">{{ $t(`settings.part.${part}`) }}</span></h1></div>
    <div class="setts__cols">
      <aside class="setts__side">
        <div class="setts__find"><Ic n="ph:magnifying-glass" /><input v-model="q" class="input" type="search" :placeholder="$t('settings.find')" :aria-label="$t('settings.find')" @keydown.enter="found[0] && open(found[0])"></div>
        <div v-if="q.trim()" class="setts__nav" role="status"><button v-for="r in found" :key="r.part + r.id" type="button" class="setts__item" @click="open(r)"><span class="line__main"><span>{{ r.label }}</span><span class="line__meta">{{ r.where }}</span></span></button><p v-if="!found.length" class="field__hint py-3">{{ $t('settings.notFound') }}</p></div>
        <nav v-else class="setts__nav" :aria-label="$t('nav.settings')"><NuxtLink v-for="p in SETTINGS_PARTS" :key="p" class="setts__item" :class="{ 'is-active': part === p }" :to="`/settings/${p}`" :aria-current="part === p ? 'page' : undefined"><Ic :n="SETTINGS_ICONS[p]" /><span class="line__main">{{ $t(`settings.part.${p}`) }}</span><Ic n="ph:caret-right" class="setts__go" /></NuxtLink></nav>
      </aside>
      <div v-if="part" class="setts__body"><h2 class="setts__title only-desktop">{{ $t(`settings.part.${part}`) }}</h2><component :is="VIEWS[part]" :key="part" /></div>
    </div>
  </div>
</template>
