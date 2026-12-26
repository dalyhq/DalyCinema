<script setup lang="ts">
import type { Indexer, Plugin, PluginAvailable, PluginTest } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const route = useRoute()
const id = String((route.params as { id: string }).id)
const { t } = useI18n()
const auth = useAuth()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()

const { data: agent } = useHomeAgent()
const form = ref<PluginForm>({})
const dropped = ref<string[]>([])
/** Источник, который появился из этого плагина: у него свой приоритет */
const source = shallowRef<Indexer | null>(null)
function take(p: Plugin) { form.value = pluginForm(p.settings, p.values); dropped.value = [] }
async function readSource(p: Plugin) { source.value = auth.downloadsOn && p.enabled && p.provides.includes('indexer') ? (await api.get<Indexer[]>('/admin/indexers')).find(i => i.pluginId === p.id) ?? null : null }
const { data: own, error, reload } = useLoad(async () => {
  const p = (await api.get<Plugin[]>('/admin/plugins')).find(x => x.id === id)
  if (!p) throw new ApiFailure(404, 'not_found', '')
  take(p)
  await readSource(p)
  return p
})
const missing = computed(() => error.value instanceof ApiFailure && error.value.code === 'not_found')
useHead({ title: () => own.value?.name ?? t('admin.plugins') })

const TABS = ['setup', 'can', 'page', 'about', 'log', 'versions'] as const
const tabs = computed(() => TABS.filter(x => (x !== 'page' || own.value?.hasPage) && (x !== 'can' || own.value?.abilities)))
const tab = ref(TABS.find(x => x === route.query.tab) ?? 'setup')
watch(tab, x => navigateTo({ query: x === 'setup' ? {} : { tab: x } }, { replace: true }))

// ─── Настройки: сохраняются вместе, потому что плагин проверяет их разом (логин и пароль — пара) ───
const shown = computed(() => pluginGroups(own.value ? pluginShown(own.value.settings, form.value) : []))
/** Зеркало, выбранное в настройках: cookie нужны от него */
const chosenHosts = computed(() => Object.values(form.value).flatMap(v => (typeof v === 'string' && own.value?.hosts.includes(v.trim()) ? [v.trim()] : [])))
const changes = computed(() => (own.value ? pluginChanges(own.value.settings, own.value.values, form.value, dropped.value) : {}))
const issues = computed(() => (own.value ? pluginIssues(own.value.settings, form.value, own.value.hasSecrets, dropped.value) : {}))
const dirty = computed(() => Object.keys(changes.value).length > 0)
const blocked = computed(() => Object.keys(issues.value).length > 0)
/** Что сервер или сам плагин сказал про поле */
const said = ref<Record<string, string>>({})
watch(form, () => { said.value = {} }, { deep: true })
/** Ответ на правку приходит целиком, но недописанные настройки он не трогает */
async function patch(body: object, keep = true) {
  const p = await api.patch<Plugin>(`/admin/plugins/${id}`, body)
  own.value = p
  if (!keep) take(p)
  return p
}
async function save() {
  busy.value = true
  try { await patch({ values: changes.value }, false); ui.toast(t('admin.saved')); return true }
  catch (e) {
    const field = e instanceof ApiFailure ? e.field : undefined
    // Ошибку у поля говорим на месте, остальные — уведомлением
    if (!field || !own.value?.settings.some(s => s.key === field)) { ui.toast(fmt.error(e)); return false }
    said.value = { [field]: fmt.error(e) }
    await nextTick()
    document.querySelector<HTMLElement>(`#plug-${CSS.escape(field)} :is(input, textarea, button)`)?.focus()
    return false
  }
  finally { busy.value = false }
}
/** Ответ карточкой — сразу она, иначе спросим заново */
const joined = async (p: Plugin | null) => { if (p) own.value = p; else await reload() }
useOAuthReturn(reload)
async function enable(enabled: boolean) {
  // Включить без обязательных настроек нельзя, а заполненное заодно сохраняем
  if (enabled && blocked.value) { tab.value = 'setup'; ui.toast(t('plugin.lacks')); return }
  await act(async () => { await readSource(await patch({ enabled, ...(enabled && dirty.value && { values: changes.value }) }, !enabled)) })
}
const savePriority = async (v: unknown) => { source.value = await api.patch<Indexer>(`/admin/indexers/${source.value!.id}`, { priority: v }) ?? { ...source.value!, priority: v as number } }

// ─── Проверка ───
const q = useLocalStorage('dc_source_q', '')
const looking = ref(false)
const seen = shallowRef<PluginTest | null>(null)
const searches = computed(() => !!own.value?.provides.some(a => a === 'indexer' || a === 'subtitles' || a === 'metadata'))
async function look() {
  if (dirty.value && !await save()) return
  looking.value = true
  try { seen.value = await api.post<PluginTest>(`/admin/plugins/${id}/test`, { q: searches.value ? q.value.trim() || undefined : undefined }) }
  catch (e) { seen.value = { ok: false, error: fmt.error(e) } }
  looking.value = false
}

// ─── Версии и удаление ───
const installing = ref(false)
const from = shallowRef<{ url: string, sha256: string, name: string } | null>(null)
const update = () => act(async () => {
  const p = (await api.get<PluginAvailable[]>('/admin/plugins/available')).find(x => x.key === own.value!.key && x.version === own.value!.update)
  from.value = p ? { url: p.url, sha256: p.sha256, name: p.name } : null
  installing.value = true
})
const updated = async (p: Plugin) => { ui.toast(t('plugin.updated', { name: p.name })); seen.value = null; await reload() }
const back = ref('')
const backOpen = computed({ get: () => !!back.value, set: (o) => { if (!o) back.value = '' } })
const rollback = () => act(async () => { const p = await api.post<Plugin>(`/admin/plugins/${id}/rollback`, { version: back.value }); back.value = ''; own.value = p; take(p) }, t('plg.rolledBack'))
const removing = ref(false)
const remove = async () => { if (await act(() => api.del(`/admin/plugins/${id}`))) await navigateTo('/admin/plugins') }
const menu = (el: Element) => ui.openMenu(own.value!.name, [
  ...(own.value!.update ? [{ icon: 'ph:arrow-circle-up', label: t('plugin.updateTo', { v: own.value!.update }), act: update }] : []),
  { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { removing.value = true } },
], el)
const rests = computed(() => own.value?.enabled && !!own.value.restingUntil && Date.parse(own.value.restingUntil) > Date.now())
const sec = (ms: number) => t('plg.sec', { s: decimal(ms / 1000, fmt.locale.value, ms < 1000 ? 2 : 1) })
</script>

<template>
  <div>
    <StateBlock v-if="missing" icon="ph:puzzle-piece" :title="$t('plg.noSuch')"><NuxtLink class="btn btn--ghost" to="/admin/plugins">{{ $t('admin.plugins') }}</NuxtLink></StateBlock>
    <ErrorBlock v-else-if="error && !own" :error="error" @retry="reload" />
    <template v-if="own">
      <header class="plughead"><NuxtLink class="icon-btn -ml-3" to="/admin/plugins" :aria-label="$t('act.back')"><Ic n="ph:arrow-left" /></NuxtLink><PluginIcon :icon="own.icon" :ability="mainAbility(own.provides)" :size="72" /><div class="plughead__main"><h1 class="page__title page__title--keep">{{ own.name }}</h1><p class="line__meta wrap-anywhere"><Dots :parts="[$t('plugin.version', { v: own.version }), $t('plugin.by', { name: own.author })]" /></p></div><Toggle :model-value="own.enabled" :label="$t('plugin.on')" @update:model-value="enable" /><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: own.name })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></header>
      <NeedsLogin v-if="own.enabled && own.needsLogin" :note="own.lastError" />
      <div v-else-if="rests || own.lastError" class="notice2"><Ic n="ph:warning-circle" class="text-danger!" /><div class="notice2__main"><b>{{ rests ? $t('plg.resting', { time: timeOf(own.restingUntil!, fmt.locale.value) }) : $t('plg.failed') }}</b><span class="wrap-anywhere">{{ own.lastError }}</span></div><button type="button" class="btn btn--text btn--sm" @click="tab = 'log'">{{ $t('plugin.log') }}</button></div>
      <div v-if="source?.changedAt" class="notice2"><Ic n="ph:warning-circle" class="text-danger!" /><div class="notice2__main"><b>{{ $t('source.changed') }}</b><span>{{ $t('source.changedNote') }}</span></div></div>
      <div v-if="own.update" class="notice2"><Ic n="ph:arrow-circle-up" /><div class="notice2__main"><b>{{ $t('plugin.hasUpdate', { v: own.update }) }}</b></div><button type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="update">{{ $t('plugin.update') }}</button></div>
      <div class="seg -ml-3 who2__tabs" role="radiogroup" :aria-label="$t('title.sections')"><button v-for="x in tabs" :key="x" type="button" role="radio" :aria-checked="tab === x" @click="tab = x">{{ $t(`plg.tab.${x}`) }}</button></div>

      <div v-if="tab === 'setup'" class="src">
        <div class="min-w-0">
          <p v-if="!own.enabled" class="sect__lead">{{ $t(blocked ? 'plugin.lacks' : 'plg.offNote') }}</p>
          <PluginCommon :p="own" :patch="patch" @done="joined" />
          <form v-if="own.settings.length" class="form mb-8" @submit.prevent="save">
            <template v-for="g in shown" :key="g.name ?? ''"><h2 v-if="g.name" class="sect__title mt-4 mb-0!">{{ g.name }}</h2><PluginField v-for="s in g.items" :key="s.key" v-model="form[s.key]!" v-model:dropped="dropped" :s="s" :kept="own.hasSecrets.includes(s.key)" :issue="issues[s.key]" :said="said[s.key]" :hosts="own.hosts" :host="chosenHosts" /></template>
            <div class="form__actions"><button class="btn btn--play" :disabled="busy || !dirty || blocked">{{ $t('act.save') }}</button><button v-if="dirty" type="button" class="btn btn--text" :disabled="busy" @click="take(own)">{{ $t('act.cancel') }}</button></div>
          </form>
          <AutoRow v-if="source" :name="$t('source.priority')" :note="$t('source.priorityNote')" kind="number" :min="1" :max="50" :value="source.priority ?? 25" :save="savePriority" />
          <AutoRow :name="$t('plugin.home')" :note="$t('plugin.homeNote')" kind="switch" :value="own.home" :save="v => patch({ home: v })" />
          <ViaAgent v-if="own.viaAgent != null && own.hosts.length" :value="own.viaAgent" :agent="agent" :save="v => patch({ viaAgent: v })" />
          <AutoRow v-if="own.autoUpdate != null" :name="$t('plg.auto')" :note="$t('plg.autoNote')" kind="switch" :value="own.autoUpdate" :save="v => patch({ autoUpdate: v })" />
        </div>
        <section v-if="source" class="src__see" :aria-label="$t('admin.test')"><SourceTrial :id="source.id" :before="async () => !dirty || (!blocked && await save())" :label="dirty ? $t('plugin.saveTest') : undefined" /></section>
        <section v-else class="src__see" :aria-label="$t('admin.test')">
          <form class="flex gap-2" @submit.prevent="look"><input v-if="searches" v-model="q" class="input input--sm min-w-0 flex-1" type="search" :placeholder="$t('source.tryQuery')" :aria-label="$t('source.tryQuery')"><button class="btn btn--ghost h-10! flex-none" :disabled="looking || busy || (dirty && blocked)"><Ic :n="looking ? 'ph:circle-notch' : 'ph:pulse'" :class="{ spin: looking }" /><span>{{ $t(dirty ? 'plugin.saveTest' : 'admin.test') }}</span></button></form>
          <p v-if="!seen" class="field__hint mt-3">{{ $t(searches ? 'plugin.tryNote' : 'plugin.tryPlain') }}</p>
          <template v-else>
            <p class="mt-4 text-sm wrap-anywhere" :class="seen.ok ? 'text-fg-2' : 'text-danger'" role="status">{{ seen.ok ? (seen.items?.length ? $t('plugin.found', { n: seen.items.length }) : $t(seen.items ? 'plugin.foundNone' : 'plugin.fine')) : seen.error || $t('err.common') }}</p>
            <div v-if="seen.items?.length" class="lines src__items mt-3" tabindex="0" :aria-label="$t('admin.test')"><div v-for="(i, k) in seen.items" :key="k" class="line min-h-0!"><span class="line__main"><span class="line__name whitespace-normal! wrap-anywhere">{{ i.title }}</span><span v-if="i.note" class="line__meta wrap-anywhere">{{ i.note }}</span></span></div></div>
          </template>
        </section>
      </div>

      <PluginAbilities v-else-if="tab === 'can'" :p="own" />

      <template v-else-if="tab === 'page'"><p v-if="!own.enabled" class="sect__lead">{{ $t('plg.pageOff') }}</p><PluginPageView v-else :id="id" /></template>

      <div v-else-if="tab === 'about'"><p class="state__text mb-7 max-w-[70ch] wrap-anywhere">{{ own.description }}</p>
        <PluginSheet :p="{ ...own, changelog: null }" :home="own.home">
          <NuxtLink v-if="source" class="link justify-self-start" to="/admin/sources">{{ $t('admin.sources') }}</NuxtLink><NuxtLink v-else-if="own.provides.includes('metadata')" class="link justify-self-start" to="/admin/plugins/providers">{{ $t('adm.page.providers') }}</NuxtLink>
          <template #side>
            <section v-if="own.stats"><h3 class="plug__title">{{ $t('plg.speed') }}</h3><dl class="tally"><div><dt>{{ $t('plg.calls') }}</dt><dd>{{ own.stats.calls.toLocaleString(fmt.locale.value) }}</dd></div><div><dt>{{ $t('plg.failures') }}</dt><dd>{{ own.stats.failures.toLocaleString(fmt.locale.value) }}</dd></div><div v-if="own.stats.avgMs != null"><dt>{{ $t('plg.avg') }}</dt><dd>{{ sec(own.stats.avgMs) }}</dd></div><div v-if="own.stats.lastMs != null"><dt>{{ $t('plg.last') }}</dt><dd>{{ sec(own.stats.lastMs) }}</dd></div></dl></section>
            <section><h3 class="plug__title">{{ $t('plugin.sum') }}</h3><p class="plug__sum">{{ own.sha256 }}</p></section>
          </template>
        </PluginSheet>
      </div>

      <PluginLog v-else-if="tab === 'log'" :id="id" />

      <div v-else>
        <section class="sect"><h2 class="sect__title mb-2">{{ $t('plg.nowVersion', { v: own.version }) }}</h2><MdText v-if="own.changelog" :text="own.changelog" /><p v-else class="sect__lead">{{ $t('plg.noChangelog') }}</p></section>
        <section class="sect"><h2 class="sect__title">{{ $t('plg.previous') }}</h2><p class="sect__lead">{{ $t(own.versions?.length ? 'plg.previousNote' : 'plg.previousNone') }}</p>
          <div v-if="own.versions?.length" class="lines"><div v-for="v in own.versions" :key="v.version" class="line"><span class="line__main"><span class="line__name">{{ v.version }}</span><span class="line__meta">{{ $t('plg.stood', { date: fmt.date(v.installedAt, { day: 'numeric', month: 'long', year: 'numeric' }) }) }}</span></span><button type="button" class="btn btn--text" :disabled="busy" @click="back = v.version">{{ $t('plg.rollback') }}</button></div></div></section>
      </div>
      <PluginInstall v-model:open="installing" :from="from" :homes="own.home ? [own.key] : []" @done="updated" />
      <Confirm v-model:open="backOpen" :title="$t('plg.rollbackQ', { v: back })" :text="$t('plg.rollbackText')" :action="$t('plg.rollback')" :busy="busy" @confirm="rollback" />
      <Confirm v-model:open="removing" :title="$t('plugin.removeQ', { name: own.name })" :text="$t('plugin.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
    </template>
  </div>
</template>
