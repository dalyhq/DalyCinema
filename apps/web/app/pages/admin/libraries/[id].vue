<script setup lang="ts">
import type { Library, LibraryOptions, Provider } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const route = useRoute()
const id = String((route.params as { id: string }).id)
const { t, locale } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()
const { data, error, reload } = useLoad(async () => {
  const [libraries, providers] = await Promise.all([api.get<Library[]>('/admin/libraries'), api.get<Provider[]>('/admin/providers').catch(() => [])])
  const own = libraries.find(l => l.id === id)
  if (!own) throw new ApiFailure(404, 'not_found', '')
  return { own, others: libraries.filter(l => l.id !== id), providers }
})
const own = computed(() => data.value?.own)
const missing = computed(() => error.value instanceof ApiFailure && error.value.status === 404)
useHead({ title: () => own.value?.name ?? t('admin.libraries') })
useIntervalFn(() => { if (own.value?.scanning) reload() }, 2000)

async function patch(body: object) {
  const next = await api.patch<Library>(`/admin/libraries/${id}`, body)
  data.value = { ...data.value!, own: { ...data.value!.own, ...next } }
}
/** Параметры отправляем целиком: так верно и для сервера, который их не сливает */
const set = <K extends keyof LibraryOptions>(k: K) => (v: unknown) => patch({ options: { ...own.value!.options!, [k]: v } })
const reorder = (k: 'providers' | 'imageProviders', to: string[], undo = true) => act(async () => {
  const was = own.value!.options![k]
  await set(k)(to)
  if (undo) ui.toast(t('admin.saved'), { action: t('act.undo'), key: 'order', onAction: () => reorder(k, was, false) })
})
const names = (codes: readonly string[], type: 'language' | 'region') => { const n = new Intl.DisplayNames([locale.value], { type }); return codes.map(value => { const x = n.of(value) ?? value; return { value, label: x[0]!.toLocaleUpperCase() + x.slice(1) } }) }
const langs = computed(() => [{ value: '', label: t('lib.asServer') }, ...names(LANGS, 'language')])
const imageLangs = computed(() => [{ value: '', label: t('lib.asText') }, ...names(LANGS, 'language')])
const countries = computed(() => [{ value: '', label: t('lib.asServer') }, ...names(COUNTRIES, 'region')])
const subs = computed(() => names([...new Set([...LANGS.slice(0, 3), 'ja', ...(own.value?.options?.subtitleLangs ?? [])])], 'language'))
const refresh = computed(() => [{ value: '', label: t('lib.never') }, ...[7, 30, 90, 180].map(n => ({ value: String(n), label: t('lib.every', { n }, n) }))])
const toggleSub = (v: string) => act(() => { const now = own.value!.options!.subtitleLangs; return set('subtitleLangs')(now.includes(v) ? now.filter(x => x !== v) : [...now, v]) })

// ─── Папки ───
const paths = computed(() => (own.value ? libraryPaths(own.value) : []))
const adding = ref(false)
const taken = computed(() => [...paths.value, ...(data.value?.others ?? []).flatMap(libraryPaths)])
const add = (p: string) => act(async () => { await patch({ paths: [...paths.value, p] }); adding.value = false; if (!own.value!.scanning) await api.post(`/admin/libraries/${id}/scan`); await reload() }, t('lib.folderAdded'))
const dropping = ref('')
const dropOpen = computed({ get: () => !!dropping.value, set: (o) => { if (!o) dropping.value = '' } })
const drop = () => act(async () => { await patch({ paths: paths.value.filter(p => p !== dropping.value) }); dropping.value = '' })

const scan = () => act(async () => { await api.post(`/admin/libraries/${id}/scan`); await reload() })
const removing = ref(false)
const remove = async () => { if (await act(() => api.del(`/admin/libraries/${id}`))) await navigateTo('/admin/libraries') }
</script>

<template>
  <div>
    <StateBlock v-if="missing" icon="ph:folder" :title="$t('lib.noSuch')"><NuxtLink class="btn btn--ghost" to="/admin/libraries">{{ $t('admin.libraries') }}</NuxtLink></StateBlock>
    <ErrorBlock v-else-if="error && !own" :error="error" @retry="reload" />
    <template v-if="own">
      <header class="subhead"><NuxtLink class="icon-btn -ml-3" to="/admin/libraries" :aria-label="$t('act.back')"><Ic n="ph:arrow-left" /></NuxtLink><div class="subhead__main"><h1 class="page__title page__title--keep">{{ own.name }}</h1><p class="line__meta"><Dots :parts="[$t(`admin.kind.${own.kind}`), $t('n.titles', own.titleCount), $t('n.files', own.fileCount), own.scanning ? null : own.lastScanAt ? $t('admin.scanned', { ago: fmt.ago(own.lastScanAt) }) : $t('admin.neverScanned')]" /></p></div>
        <button type="button" class="btn btn--ghost btn--sm" :disabled="busy || own.scanning" @click="scan"><Ic :n="own.scanning ? 'ph:circle-notch' : 'ph:arrow-clockwise'" :class="{ spin: own.scanning }" /><span>{{ $t(own.scanning ? 'admin.scanning' : 'admin.scan') }}</span></button></header>
      <section class="sect"><AutoRow :name="$t('admin.libName')" kind="text" :value="own.name" :save="v => patch({ name: v })" /><AutoRow :name="$t('lib.enabled')" :note="$t('lib.enabledNote')" kind="switch" :value="own.enabled" :save="v => patch({ enabled: v })" /><AutoRow v-if="own.options" :name="$t('lib.hide')" :note="$t('lib.hideNote')" kind="switch" :value="own.options.hideFromHome" :save="set('hideFromHome')" /></section>

      <section class="sect"><h2 class="sect__title">{{ $t('lib.folders') }}</h2><p class="sect__lead">{{ $t('lib.foldersNote') }}</p>
        <div class="lines"><div v-for="p in paths" :key="p" class="line min-h-[56px]!"><Ic class="line__ic" n="ph:folder" /><span class="line__main line__name whitespace-normal! wrap-anywhere">{{ p }}</span><button v-if="own.paths && paths.length > 1" type="button" class="icon-btn" :aria-label="$t('settings.remove', { name: p })" @click="dropping = p"><Ic n="ph:x" /></button></div></div>
        <div v-if="own.paths" class="mt-3"><button type="button" class="btn btn--text -ml-3" @click="adding = true"><Ic n="ph:plus" /><span>{{ $t('lib.addFolder') }}</span></button></div></section>

      <template v-if="own.options">
        <section class="sect"><h2 class="sect__title mb-3">{{ $t('lib.about') }}</h2>
          <AutoRow :name="$t('lib.lang')" kind="choice" :value="own.options.metadataLang" :options="langs" :save="set('metadataLang')" />
          <AutoRow :name="$t('lib.imageLang')" :note="$t('lib.imageLangNote')" kind="choice" :value="own.options.imageLang" :options="imageLangs" :save="set('imageLang')" />
          <AutoRow :name="$t('lib.country')" :note="$t('lib.countryNote')" kind="choice" :value="own.options.country" :options="countries" :save="set('country')" />
          <AutoRow :name="$t('lib.refresh')" :note="$t('lib.refreshNote')" kind="choice" :value="own.options.refreshDays" :options="refresh" :save="set('refreshDays')" /></section>
        <section v-if="data!.providers.length" class="sect"><h2 class="sect__title">{{ $t('adm.page.providers') }}</h2><p class="sect__lead">{{ $t('lib.orderNote') }}</p><div class="orders"><div><h3 class="orders__name">{{ $t('plg.gives.info') }}</h3><ProviderOrder kind="info" :providers="data!.providers" :label="$t('plg.gives.info')" :model-value="own.options.providers" @update:model-value="reorder('providers', $event)" /></div><div><h3 class="orders__name">{{ $t('plg.gives.images') }}</h3><ProviderOrder kind="images" :providers="data!.providers" :label="$t('plg.gives.images')" :model-value="own.options.imageProviders" @update:model-value="reorder('imageProviders', $event)" /></div></div></section>
        <section class="sect"><h2 class="sect__title mb-3">{{ $t('lib.files') }}</h2>
          <AutoRow :name="$t('lib.watch')" :note="$t('lib.watchNote')" kind="switch" :value="own.options.watch" :save="set('watch')" />
          <AutoRow :name="$t('lib.readNfo')" :note="$t('lib.readNfoNote')" kind="switch" :value="own.options.readNfo" :save="set('readNfo')" />
          <AutoRow :name="$t('lib.writeNfo')" :note="$t('lib.writeNfoNote')" kind="switch" :value="own.options.writeNfo" :save="set('writeNfo')" />
          <AutoRow :name="$t('lib.chapters')" :note="$t('lib.chaptersNote')" kind="switch" :value="own.options.chapterImages" :save="set('chapterImages')" />
          <div class="set items-start!"><span class="set__main"><span class="set__name">{{ $t('lib.subs') }}</span><span class="set__note">{{ $t('lib.subsNote') }}</span></span><span class="chips access__libs" role="group" :aria-label="$t('lib.subs')"><button v-for="s in subs" :key="s.value" type="button" class="chip" :aria-pressed="own.options.subtitleLangs.includes(s.value)" :disabled="busy" @click="toggleSub(s.value)"><Ic v-if="own.options.subtitleLangs.includes(s.value)" n="ph:check" />{{ s.label }}</button></span></div></section>
      </template>
      <section class="sect"><button type="button" class="btn btn--danger" @click="removing = true"><Ic n="ph:trash" /><span>{{ $t('lib.remove') }}</span></button></section>

      <Modal v-model:open="adding" :title="$t('lib.addFolder')"><FolderPick :taken="taken" :busy="busy" @pick="add" /></Modal>
      <Confirm v-model:open="dropOpen" :title="$t('lib.dropQ')" :text="$t('lib.dropText', { path: dropping })" :action="$t('lib.drop')" :busy="busy" @confirm="drop" />
      <Confirm v-model:open="removing" :title="$t('admin.libRemoveQ', { name: own.name })" :text="$t('admin.libRemoveText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
    </template>
  </div>
</template>
