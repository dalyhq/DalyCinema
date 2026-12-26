<script setup lang="ts">
import type { Plugin, PluginAvailable, PluginTest } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const auth = useAuth()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()
const { data, error, reload } = useLoad(() => api.get<Plugin[]>('/admin/plugins'))
const { away } = useHomeAgent()

const installing = ref(false)
const from = shallowRef<{ url: string, sha256: string, name: string } | null>(null)
/** Версия из каталога; каталог могли убрать — тогда адрес спросим */
const update = (p: Plugin) => act(async () => {
  const x = (await api.get<PluginAvailable[]>('/admin/plugins/available')).find(a => a.key === p.key && a.version === p.update)
  from.value = x ? { url: x.url, sha256: x.sha256, name: x.name } : null
  installing.value = true
})
function add() { from.value = null; installing.value = true }
async function installed(p: Plugin, updated: boolean) {
  ui.toast(t(updated ? 'plugin.updated' : 'plugin.installed', { name: p.name }))
  // Новый плагин выключен: дальше его настраивают и включают
  if (updated) await reload()
  else await navigateTo(`/admin/plugins/${p.id}`)
}

const testing = ref('')
async function test(p: Plugin) {
  testing.value = p.id
  await act(async () => { const r = await api.post<PluginTest>(`/admin/plugins/${p.id}/test`); ui.toast(r.ok ? t('plugin.works', { name: p.name }) : r.error || t('err.common')); await reload() })
  testing.value = ''
}
async function toggle(p: Plugin, enabled: boolean) {
  if (enabled && pluginLacks(p)) { ui.toast(t('plugin.lacks')); await navigateTo(`/admin/plugins/${p.id}`); return }
  await act(async () => { await api.patch(`/admin/plugins/${p.id}`, { enabled }) })
  await reload()
}
const removing = shallowRef<Plugin | null>(null)
const asking = computed({ get: () => !!removing.value, set: (o) => { if (!o) removing.value = null } })
const remove = () => act(async () => { await api.del(`/admin/plugins/${removing.value!.id}`); removing.value = null; await reload() })
const menu = (p: Plugin, el: Element) => ui.openMenu(p.name, [
  { icon: 'ph:pulse', label: t('admin.test'), act: () => test(p) },
  ...(p.hasPage && p.enabled ? [{ icon: 'ph:browser', label: t('plg.openPage'), act: () => navigateTo(`/admin/plugins/${p.id}?tab=page`) }] : []),
  { icon: 'ph:sliders-horizontal', label: t('plugin.setup'), act: () => navigateTo(`/admin/plugins/${p.id}`) },
  { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { removing.value = p } },
], el)
/** Обновление видно по кнопке рядом: в строке важнее, работает ли */
const look = (p: Plugin) => { const mood = pluginMood(p); return mood === 'update' ? (p.enabled ? 'works' : 'off') : mood }
const bad = (p: Plugin) => testing.value !== p.id && !away(p) && ['rests', 'failed'].includes(look(p))
function state(p: Plugin) {
  if (testing.value === p.id) return t('admin.testing')
  if (away(p)) return t('homeAgent.away')
  const mood = look(p)
  if (mood === 'rests') return t('plg.resting', { time: timeOf(p.restingUntil!, fmt.locale.value) })
  if (mood === 'failed') return p.lastError
  if (mood === 'works') return p.lastOkAt ? t('admin.okAgo', { ago: fmt.ago(p.lastOkAt) }) : t('admin.notChecked')
  return t(`plg.mood.${mood}`)
}
const pace = (p: Plugin) => p.enabled && p.stats?.avgMs != null && t('plg.pace', { s: decimal(p.stats.avgMs / 1000, fmt.locale.value) })
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.plugins') }}</h1><div class="page__end"><button type="button" class="btn btn--text btn--sm" @click="add">{{ $t('plg.ownFile') }}</button><NuxtLink class="btn btn--ghost btn--sm" to="/admin/plugins/catalog"><Ic n="ph:plus" /><span>{{ $t('plugin.openCatalog') }}</span></NuxtLink></div></div>
    <p class="sect__lead">{{ $t(auth.downloadsOn ? 'plugin.lead' : 'plugin.leadPlain') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:puzzle-piece" :title="$t('plugin.none')" :text="$t('plugin.noneText')"><NuxtLink class="btn btn--play" to="/admin/plugins/catalog">{{ $t('plugin.openCatalog') }}</NuxtLink></StateBlock>
    <div v-else class="lines"><div v-for="p in data ?? []" :key="p.id" class="line plugrow"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="48" /><NuxtLink class="line__main" :to="`/admin/plugins/${p.id}`"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="[p.provides.map(a => $t(`plugin.kind.${a}`)).join(', '), pace(p)]" /></span><span class="line__meta plugrow__mood" :class="{ 'text-danger!': bad(p) }"><Ic :n="testing === p.id ? 'ph:circle-notch' : away(p) ? 'ph:cloud-slash' : MOOD_ICONS[look(p)]" :class="{ spin: testing === p.id }" />{{ state(p) }}</span></NuxtLink>
      <button v-if="p.update" type="button" class="btn btn--ghost btn--sm plugrow__up" :disabled="busy" @click="update(p)">{{ $t('plugin.updateTo', { v: p.update }) }}</button><Toggle :model-value="p.enabled" :label="p.name" @update:model-value="v => toggle(p, v)" /><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu(p, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
    <PluginInstall v-model:open="installing" :from="from" :homes="data?.filter(p => p.home).map(p => p.key) ?? []" @done="installed" />
    <Confirm v-model:open="asking" :title="$t('plugin.removeQ', { name: removing?.name })" :text="$t('plugin.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
  </div>
</template>
