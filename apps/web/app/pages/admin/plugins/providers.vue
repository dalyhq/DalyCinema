<script setup lang="ts">
import type { Library, LibraryOptions, Provider } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Кто описывает фильмы: порядок у каждой медиатеки свой, здесь все рядом
const { t } = useI18n()
const ui = useUi()
const { data, error, reload } = useLoad(async (s) => {
  const [providers, libraries] = await Promise.all([api.get<Provider[]>('/admin/providers', undefined, s), api.get<Library[]>('/admin/libraries', undefined, s)])
  return { providers, libraries: libraries.filter(l => l.options) }
})
const old = computed(() => error.value instanceof ApiFailure && error.value.status === 404)
const { act } = useAct()
const save = (l: Library, k: 'providers' | 'imageProviders', to: string[], undo = true) => act(async () => {
  const was = l.options![k]
  await api.patch(`/admin/libraries/${l.id}`, { options: { ...l.options!, [k]: to } satisfies LibraryOptions })
  await reload()
  if (undo) ui.toast(t('admin.saved'), { action: t('act.undo'), key: 'order', onAction: () => save(l, k, was, false) })
})
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.providers') }}</h1></div>
    <p class="sect__lead">{{ $t('plg.providersLead') }}</p>
    <StateBlock v-if="old" icon="ph:article" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <div class="lines mb-10"><div v-for="p in data.providers" :key="p.id" class="line"><PluginIcon :icon="p.icon" :ability="p.pluginId ? 'metadata' : p.id" :size="48" :class="{ 'opacity-50': !p.ready }" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="[p.kinds.map((k, i) => (i ? $t(`plg.gives.${k}`).toLocaleLowerCase() : $t(`plg.gives.${k}`))).join(', '), p.pluginId && $t('adm.hit.plugin'), !p.ready && (p.note || $t('plg.notReady'))]" /></span></span><NuxtLink v-if="p.pluginId" class="btn btn--text" :to="`/admin/plugins/${p.pluginId}`">{{ $t('plugin.setup') }}</NuxtLink><NuxtLink v-else-if="p.id === 'tmdb' && !p.ready" class="btn btn--text" to="/admin/settings/info#tmdbKey">{{ $t('plugin.setup') }}</NuxtLink></div></div>
      <StateBlock v-if="!data.libraries.length" icon="ph:article" :title="$t('empty.first')" :text="$t('plg.providersEmpty')"><NuxtLink class="btn btn--ghost" to="/admin/libraries/new">{{ $t('empty.add') }}</NuxtLink></StateBlock>
      <section v-for="l in data.libraries" :key="l.id" class="sect"><h2 class="sect__title mb-3">{{ l.name }}</h2><div class="orders"><div><h3 class="orders__name">{{ $t('plg.gives.info') }}</h3><ProviderOrder kind="info" :providers="data.providers" :label="`${l.name}: ${$t('plg.gives.info')}`" :model-value="l.options!.providers" @update:model-value="save(l, 'providers', $event)" /></div><div><h3 class="orders__name">{{ $t('plg.gives.images') }}</h3><ProviderOrder kind="images" :providers="data.providers" :label="`${l.name}: ${$t('plg.gives.images')}`" :model-value="l.options!.imageProviders" @update:model-value="save(l, 'imageProviders', $event)" /></div></div></section>
    </template>
  </div>
</template>
