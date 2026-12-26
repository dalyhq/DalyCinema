<script setup lang="ts">
import type { Plugin, PluginAvailable, PluginCatalog } from '~/api/types'
import { api } from '~/api/client'
// Каталог: плагины, которые приехали с сервером, и те, что в подключённых списках
const { t } = useI18n()
const { tagName } = usePluginTags()
const ui = useUi()
const { busy, act } = useAct()
const { data, error, reload } = useLoad(async (s) => {
  const [catalogs, plugins, mine] = await Promise.all([api.get<PluginCatalog[]>('/admin/plugins/catalogs', undefined, s), api.get<PluginAvailable[]>('/admin/plugins/available', undefined, s), api.get<Plugin[]>('/admin/plugins', undefined, s)])
  return { catalogs, plugins, mine }
})
const q = ref('')
const tag = ref('')
/** Разделы пишет автор; нет — судим по тому, что плагин умеет */
const tags = (p: PluginAvailable) => (p.categories?.length ? p.categories : p.provides ?? [])
const allTags = computed(() => [...new Set((data.value?.plugins ?? []).flatMap(tags))])
const from = (p: PluginAvailable) => (p.catalog === 'builtin' ? t('plg.builtin') : p.catalog)
/** Приехал с сервером или из каталога DalyCinema — выше остальных */
const ours = (p: PluginAvailable) => p.catalog === 'builtin' || !!data.value?.catalogs.some(c => c.official && c.name === p.catalog)
const found = computed(() => {
  const list = (data.value?.plugins ?? []).filter(p => !tag.value || tags(p).includes(tag.value))
  return q.value.trim() ? findIn(list.map(p => ({ ...p, more: `${p.description} ${p.author} ${tags(p).map(tagName).join(' ')}` })), q.value, 100) : [...list].sort((a, b) => Number(ours(b)) - Number(ours(a)))
})
const mine = (p: PluginAvailable) => data.value?.mine.find(x => x.key === p.key)
/** Стоит, но с ним что-то не так: об этом говорим вместо «Установлен» */
const mood = (p: PluginAvailable) => { const own = mine(p); return own && (stale(p) && pluginMood(own) !== 'lacks' ? 'update' : pluginMood({ ...own, update: null })) }
const stale = (p: PluginAvailable) => !!p.installed && p.installed !== p.version

const cur = shallowRef<PluginAvailable | null>(null)
const open = computed({ get: () => !!cur.value, set: (o) => { if (!o) cur.value = null } })
const installing = ref(false)
const picked = shallowRef<{ url: string, sha256: string, name: string } | null>(null)
function install(p: PluginAvailable) { cur.value = null; picked.value = { url: p.url, sha256: p.sha256, name: p.name }; installing.value = true }
async function installed(p: Plugin, updated: boolean) {
  ui.toast(t(updated ? 'plugin.updated' : 'plugin.installed', { name: p.name }))
  if (updated) await reload()
  else await navigateTo(`/admin/plugins/${p.id}`)
}
const address = ref('')
const connect = () => act(async () => { await api.post('/admin/plugins/catalogs', { url: address.value.trim() }); address.value = ''; await reload() }, t('plugin.catalogAdded'))
const disconnect = (c: PluginCatalog) => act(async () => {
  await api.del(`/admin/plugins/catalogs/${c.id}`)
  await reload()
  ui.toast(t('plugin.catalogGone', { name: c.name || c.url }), { action: t('act.undo'), onAction: () => act(async () => { await api.post('/admin/plugins/catalogs', { url: c.url }); await reload() }) })
})
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('plugin.tab.catalog') }}</h1><div v-if="data?.plugins.length" class="page__end admin__find"><input v-model="q" class="input input--sm" type="search" :placeholder="$t('plugin.search')" :aria-label="$t('plugin.search')"></div></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-else-if="data">
      <div v-if="allTags.length > 1" class="chips mb-4" role="group" :aria-label="$t('plg.tags')"><button type="button" class="chip" :aria-pressed="!tag" @click="tag = ''">{{ $t('ppl.states.all') }}</button><button v-for="x in allTags" :key="x" type="button" class="chip" :aria-pressed="tag === x" @click="tag = tag === x ? '' : x">{{ tagName(x) }}</button></div>
      <p v-if="!found.length" class="state__text" role="status">{{ $t(data.plugins.length ? 'plugin.nothing' : data.catalogs.length ? 'plugin.catalogEmpty' : 'plg.noCatalogs') }}</p>
      <ul v-else class="shop"><li v-for="p in found" :key="p.catalog + p.key" class="shop__one">
        <div class="shop__head"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="48" /><div class="min-w-0 flex-1"><h2 class="shop__name"><button type="button" @click="cur = p"><span>{{ p.name }}</span></button></h2><p class="shop__by">{{ p.author }}</p></div></div>
        <p class="shop__text">{{ p.description }}</p>
        <div class="shop__foot"><span v-if="mood(p)" class="shop__mood" :class="`is-${mood(p)}`"><Ic :n="MOOD_ICONS[mood(p)!]" />{{ $t(`plg.mood.${mood(p)}`) }}</span><span v-else class="shop__mood"><Ic :n="signOf(mainAbility(p.provides))" />{{ tags(p).slice(0, 2).map(tagName).join(', ') }}</span>
          <button v-if="!p.installed || stale(p)" type="button" class="btn btn--ghost btn--sm" :aria-label="`${$t(p.installed ? 'plugin.update' : 'plugin.install')}: ${p.name}`" @click="install(p)">{{ $t(p.installed ? 'plugin.update' : 'plugin.install') }}</button><NuxtLink v-else-if="mine(p)" class="btn btn--text btn--sm" :to="`/admin/plugins/${mine(p)!.id}`" :aria-label="`${$t('plugin.setup')}: ${p.name}`">{{ $t('plugin.setup') }}</NuxtLink></div>
      </li></ul>
      <section class="sect"><h2 class="sect__title">{{ $t('plugin.catalogs') }}</h2><p class="sect__lead">{{ $t('plugin.catalogsNote') }}</p>
        <div v-if="data.catalogs.length" class="lines mb-5"><div v-for="c in data.catalogs" :key="c.id" class="line"><span class="line__main"><span class="line__name">{{ c.name || c.url }}</span><span v-if="c.name" class="line__meta truncate">{{ c.url }}</span><span v-if="c.error" class="line__meta text-danger!">{{ c.error }}</span></span><span v-if="c.official" class="line__meta flex-none">{{ $t('plg.official') }}</span><button v-else type="button" class="icon-btn" :disabled="busy" :aria-label="$t('plugin.catalogDrop', { name: c.name || c.url })" @click="disconnect(c)"><Ic n="ph:x" /></button></div></div>
        <form class="flex max-w-[560px] gap-2" @submit.prevent="connect"><input v-model="address" class="input input--sm min-w-0 flex-1" type="url" autocomplete="off" spellcheck="false" placeholder="https://example.org/plugins.json" :aria-label="$t('plugin.catalogUrl')"><button class="btn btn--ghost h-10! flex-none" :disabled="busy || !address.trim()">{{ $t('source.connect') }}</button></form></section>
    </template>

    <Modal v-model:open="open" :title="cur?.name ?? ''" wide>
      <template v-if="cur">
        <div class="shophead"><PluginIcon :icon="cur.icon" :ability="mainAbility(cur.provides)" :size="72" /><div class="min-w-0"><p class="line__meta">{{ cur.author }}</p><p class="state__text wrap-anywhere">{{ cur.description }}</p></div>
          <div class="shophead__acts"><button v-if="!mine(cur) || stale(cur)" type="button" class="btn btn--play" @click="install(cur)">{{ $t(cur.installed ? 'plugin.update' : 'plugin.install') }}</button><NuxtLink v-if="mine(cur)" class="btn btn--ghost" :to="`/admin/plugins/${mine(cur)!.id}`">{{ $t('plugin.open') }}</NuxtLink></div></div>
        <PluginSheet :p="cur" :home="mine(cur)?.home" :from="from(cur)" />
      </template>
    </Modal>
    <PluginInstall v-model:open="installing" :from="picked" :homes="data?.mine.filter(p => p.home).map(p => p.key) ?? []" @done="installed" />
  </div>
</template>
