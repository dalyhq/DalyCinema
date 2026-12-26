<script setup lang="ts">
import type { AppFile } from '~/api/types'
// Открыта без входа: вошедшему — внутри сайта, остальным — сама по себе
definePageMeta({ layout: false })
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const apps = useApps()
useHead({ title: t('apps.title') })
const inside = computed(() => !!auth.me?.roles.length)
const here = appHere(navigator.userAgent, navigator.maxTouchPoints)
const store = computed(() => apps.info?.appStore ?? null)
const of = (p: AppFile['platform']) => apps.info?.apps.find(a => a.platform === p)
/** Приложение для этого устройства. Нет такого — остаётся один список */
const main = computed(() => (here && here !== 'ios' ? of(here) : undefined))
const mainStore = computed(() => (here === 'ios' ? store.value : null))
/** Телевизор — сразу за Android: файл у них один */
const ORDER = ['android', 'quest', 'windows', 'macos'] as const
const listed = (p: AppFile['platform']) => !!of(p) && of(p) !== main.value
const ICONS: Record<AppFile['platform'], string> = { android: 'ph:android-logo', quest: 'ph:virtual-reality', windows: 'ph:windows-logo', macos: 'ph:laptop' }
const facts = (a: AppFile) => [a.version, fmt.size(a.sizeBytes), t('apps.since', { os: appSystem(a) })]
/** Где система сама остановит человека: Mac-версию проверила Apple, ей подсказка не нужна */
const hint = (p: AppFile['platform']) => (p === 'macos' ? '' : t(`apps.hint.${p}`))
/** В списке подсказка появляется у того, что начали скачивать */
const taken = ref<AppFile['platform'] | null>(null)
const { host: site, origin } = location
</script>

<template>
  <NuxtLayout :name="inside ? 'default' : 'bare'">
    <div class="page--plain page--narrow" :class="{ 'apps--open': !inside }">
      <header v-if="!inside" class="legal__top"><NuxtLink to="/" class="legal__home"><Glyph class="legal__glyph" /><span>{{ auth.methods?.serverName || 'DalyCinema' }}</span></NuxtLink></header>
      <h1 class="page__title">{{ $t('apps.title') }}</h1>
      <ErrorBlock v-if="apps.error && !apps.info" :error="apps.error" @retry="apps.load()" />
      <p v-else-if="apps.info && !apps.any" class="apps__none">{{ $t('apps.none') }}</p>
      <template v-else-if="apps.info">
        <div v-if="main" class="apps__main">
          <a class="btn btn--play" :href="appLink(main)" download><Ic n="ph:download-simple" /><span>{{ $t('apps.get', { os: APP_NAMES[main.platform] }) }}</span></a>
          <p class="line__meta"><Dots :parts="facts(main)" /></p>
          <p v-if="hint(main.platform)" class="apps__hint">{{ hint(main.platform) }}</p>
        </div>
        <div v-else-if="mainStore" class="apps__main"><a class="btn btn--play" :href="mainStore" rel="noopener"><Ic n="ph:app-store-logo" /><span>{{ $t('apps.store') }}</span></a></div>
        <ul class="lines apps__list">
          <li v-if="store && !mainStore"><a class="line line--btn" :href="store" target="_blank" rel="noopener"><Ic class="line__ic" n="ph:apple-logo" /><span class="line__main"><span class="line__name">{{ $t('apps.apple') }}</span><span class="line__meta">App Store</span></span><Ic class="line__ic" n="ph:arrow-up-right" /></a></li>
          <template v-for="p in ORDER" :key="p">
            <li v-if="listed(p)">
              <a class="line line--btn" :href="appLink(of(p)!)" download @click="taken = p"><Ic class="line__ic" :n="ICONS[p]" /><span class="line__main"><span class="line__name">{{ APP_NAMES[p] }}</span><span class="line__meta"><Dots :parts="[p === 'android' && $t('apps.android'), ...facts(of(p)!)]" /></span></span><Ic class="line__ic" n="ph:download-simple" /></a>
              <p class="apps__hint apps__hint--in" role="status">{{ taken === p ? hint(p) : '' }}</p>
            </li>
            <li v-if="p === 'android' && of(p)" class="line apps__tv"><Ic class="line__ic" n="ph:television-simple" /><div class="line__main"><h2 class="line__name">{{ $t('apps.tv') }}</h2><p class="line__meta">{{ $t('apps.tvHow') }}</p><p class="apps__addr">{{ site }}/apk</p></div></li>
          </template>
        </ul>
        <div v-if="of('android') || store" class="apps__qr only-desktop"><QrCode :text="`${origin}/apps`" :label="$t('apps.qr', { url: `${site}/apps` })" /><p>{{ $t('apps.phone') }}</p></div>
      </template>
    </div>
  </NuxtLayout>
</template>
