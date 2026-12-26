<script setup lang="ts">
import type { Indexer, IndexerPreset } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { data, error, reload } = useLoad(() => api.get<Indexer[]>('/admin/indexers'))
const { away } = useHomeAgent()
const { data: presets } = useLoad(() => api.get<IndexerPreset[]>('/admin/indexers/presets'))
const ready = computed(() => (data.value ? presets.value?.filter(p => !data.value!.some(i => i.url === p.url)) : null))
const { busy, act } = useAct()
const testing = ref('')
const sorted = computed(() => [...data.value ?? []].sort((a, b) => (a.priority ?? 25) - (b.priority ?? 25) || a.name.localeCompare(b.name)))
const paused = (i: Indexer) => !!i.pausedUntil && Date.parse(i.pausedUntil) > Date.now()
const clockAt = (iso: string) => new Date(iso).toLocaleTimeString(fmt.locale.value, { hour: '2-digit', minute: '2-digit' })
const numbers = (i: Indexer) => (i.stats?.searches ? [t('n.searches', i.stats.searches), i.stats.failures ? t('n.failures', i.stats.failures) : null, i.stats.avgMs != null ? t('source.avg', { s: decimal(i.stats.avgMs / 1000, fmt.locale.value) }) : null, i.stats.taken ? t('source.taken', { n: i.stats.taken }) : null] : [])
const all = ref(false)
const trying = shallowRef<Indexer | null>(null)
const tryOpen = computed({ get: () => !!trying.value, set: (o) => { if (!o) { trying.value = null; reload() } } })
async function testAll() {
  all.value = true
  await act(async () => {
    const r = await api.post<{ ok: boolean }[]>('/admin/indexers/test')
    await reload()
    ui.toast(t('source.testedAll', { n: r.filter(x => x.ok).length, total: r.length }))
  })
  all.value = false
}
async function test(i: Pick<Indexer, 'id' | 'name'>) {
  testing.value = i.id
  await act(async () => { const r = await api.post<{ ok: boolean, error?: string }>(`/admin/indexers/${i.id}/test`); ui.toast(r.ok ? t('admin.sourceOk', { name: i.name }) : r.error || t('err.common')); await reload() })
  testing.value = ''
}
const addPreset = ({ name, kind, url, config }: IndexerPreset) => act(async () => {
  const made = await api.post<Indexer>('/admin/indexers', { name, kind, url, config, enabled: true })
  await reload()
  if (made) test(made)
})
/** Источник-плагин настраивают и удаляют на странице плагина */
const page = (i: Indexer) => (i.kind === 'plugin' ? `/admin/plugins/${i.pluginId}` : `/admin/sources/${i.id}`)
const menu = (i: Indexer, el: Element) => ui.openMenu(i.name, [
  { icon: 'ph:pulse', label: t('admin.test'), act: () => test(i) },
  { icon: 'ph:magnifying-glass', label: t('check.search'), act: () => { trying.value = i } },
  ...(i.kind === 'plugin'
    ? [{ icon: 'ph:puzzle-piece', plugin: i.icon ? { icon: i.icon, ability: 'indexer' } : undefined, label: t('plugin.open'), act: () => navigateTo(page(i)) }]
    : [{ icon: 'ph:pencil-simple', label: t('act.edit'), act: () => navigateTo(page(i)) }, { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => act(async () => { await api.del(`/admin/indexers/${i.id}`); await reload() }) }]),
], el)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.sources') }}</h1><div v-if="data?.length" class="page__end"><button v-if="data.length > 1" type="button" class="btn btn--text" :disabled="busy" @click="testAll"><Ic :n="all ? 'ph:circle-notch' : 'ph:pulse'" :class="{ spin: all }" />{{ $t('source.testAll') }}</button><NuxtLink class="btn btn--ghost btn--sm" to="/admin/sources/new"><Ic n="ph:plus" /><span>{{ $t('source.own') }}</span></NuxtLink></div></div>
    <p class="sect__lead">{{ $t('admin.sourcesNote') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-if="data?.length" class="lines"><div v-for="i in sorted" :key="i.id" class="line"><PluginIcon :icon="i.icon" :ability="i.kind === 'plugin' ? 'indexer' : i.kind" :size="48" /><NuxtLink class="line__main line--btn" :to="page(i)"><span class="line__name">{{ i.name }}</span><span class="line__meta truncate">{{ $t(`source.kinds.${i.kind}`) }}<template v-if="i.url"> · {{ i.url }}</template></span><span v-if="numbers(i).length" class="line__meta"><Dots :parts="numbers(i)" /></span><span v-if="paused(i) && testing !== i.id" class="line__meta text-fg-2!">{{ $t('source.paused', { time: clockAt(i.pausedUntil!) }) }}</span><span v-if="away(i) && testing !== i.id && !all" class="line__meta text-fg-2!">{{ $t('homeAgent.away') }}</span><span v-else class="line__meta" :class="{ 'text-danger!': i.lastError && testing !== i.id }">{{ testing === i.id || all ? $t('admin.testing') : i.lastError || (i.lastOkAt ? $t('admin.okAgo', { ago: fmt.ago(i.lastOkAt) }) : $t('admin.notChecked')) }}</span><span v-if="i.changedAt && testing !== i.id && !all" class="line__meta text-danger!">{{ $t('source.changed') }}</span></NuxtLink><Toggle :model-value="i.enabled" :label="i.name" @update:model-value="v => act(async () => { await api.patch(`/admin/indexers/${i.id}`, { enabled: v }); await reload() })" /><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: i.name })" @click="menu(i, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
    <section v-if="ready?.length" class="sect"><h2 class="sect__title mb-3">{{ $t('source.presets') }}</h2><div class="lines"><div v-for="p in ready" :key="p.key" class="line"><PluginIcon :ability="p.kind" :size="48" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta">{{ p.description }}</span></span><button type="button" class="btn btn--sm" :class="data?.length ? 'btn--ghost' : 'btn--play'" :disabled="busy" @click="addPreset(p)"><Ic n="ph:plus" /><span>{{ $t('source.connect') }}</span></button></div></div></section>
    <section v-if="data && !data.length" class="sect"><h2 class="sect__title">{{ $t('source.own') }}</h2><p class="sect__lead">{{ $t('source.ownNote') }}</p><NuxtLink class="btn btn--ghost" to="/admin/sources/new"><Ic n="ph:plus" /><span>{{ $t('admin.sourceAdd') }}</span></NuxtLink></section>
    <p v-if="data" class="field__hint mt-8">{{ $t('source.needCode') }} <NuxtLink class="link" to="/admin/plugins/catalog">{{ $t('source.toPlugins') }}</NuxtLink></p>
    <Modal v-model:open="tryOpen" wide :title="trying?.name ?? ''"><SourceTrial v-if="trying" :id="trying.id" /></Modal>
  </div>
</template>
