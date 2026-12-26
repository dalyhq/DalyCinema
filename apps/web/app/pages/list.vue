<script setup lang="ts">
import type { MyPage, WatchStatus } from '~/api/types'
import { api } from '~/api/client'
const route = useRoute()
const { t } = useI18n()
useHead({ title: t('nav.list') })
const TABS = ['list', 'loved', 'playlists', 'collections'] as const
const tab = computed(() => TABS.find(x => x === route.query.tab) ?? 'list')
const show = (x: string) => navigateTo({ query: x === 'list' ? {} : { tab: x } }, { replace: true })
// «Весь список» и статусы: у них свой адрес
const status = computed(() => (tab.value === 'list' ? WATCH_STATUSES.find(x => x === route.query.status) ?? null : null))
const counts = shallowRef<MyPage['counts'] | null>(null)
// Прежний сервер статусов не знает: не будет ни чисел, ни переноса
async function count() { try { counts.value = (await api.get<MyPage>('/my', { status: 'watching', anime: route.query.kind === 'anime' || undefined })).counts } catch { counts.value = null } }
watch(() => [tab.value === 'list', status.value === null, route.query.kind].join(), () => { if (tab.value === 'list') count() }, { immediate: true })
const chosen = computed<WatchStatus | ''>({ get: () => status.value ?? '', set: s => navigateTo({ query: s ? { status: s, kind: route.query.kind } : {} }, { replace: true }) })
const choices = computed(() => [{ value: '' as const, label: t('anime.wholeList') }, ...WATCH_STATUSES.map(value => ({ value, label: t(`anime.status.${value}`), count: counts.value?.[value] }))])
const importing = ref(false)
const grid = ref(0)
const creating = ref(false)
watch(tab, () => { creating.value = false })
</script>

<template>
  <div class="page--plain">
    <div class="page__head page__head--tabs"><h1 class="page__title">{{ $t('nav.list') }}</h1>
      <div class="seg scroll-x" role="radiogroup" :aria-label="$t('nav.list')"><button v-for="x in TABS" :key="x" type="button" role="radio" :aria-checked="tab === x" @click="show(x)">{{ $t(x === 'loved' ? 'love.title' : x === 'playlists' ? 'pl.title' : `coll.tab.${x}`) }}</button></div>
      <div v-if="tab === 'collections' || tab === 'playlists'" class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="creating = true"><Ic n="ph:plus" /><span>{{ $t(tab === 'playlists' ? 'pl.new' : 'coll.new') }}</span></button></div>
      <div v-else-if="tab === 'list' && counts" class="page__end"><button type="button" class="btn btn--text" @click="importing = true">{{ $t('lists.title') }}</button></div></div>
    <CollectionGrid v-if="tab === 'collections'" v-model:creating="creating" />
    <PlaylistGrid v-else-if="tab === 'playlists'" v-model:creating="creating" />
    <LovedGrid v-else-if="tab === 'loved'" />
    <StatusGrid v-else-if="status" :key="grid" :status="status" @counts="counts = $event"><template #lead><Pick v-model="chosen" :options="choices" :label="$t('anime.statusLabel')" neutral="" /></template></StatusGrid>
    <LibraryCatalog v-else :base="{ inList: true }">
      <template #lead><Pick v-if="counts" v-model="chosen" :options="choices" :label="$t('anime.statusLabel')" neutral="" /></template>
      <template #empty><StateBlock :title="$t('empty.list')" :text="$t('empty.listText')"><NuxtLink class="btn btn--ghost" to="/">{{ $t('nav.home') }}</NuxtLink></StateBlock></template>
    </LibraryCatalog>
    <ListsDialog v-model:open="importing" @done="grid++; count()" />
  </div>
</template>
