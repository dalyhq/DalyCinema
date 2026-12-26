<script setup lang="ts">
import type { Download, Release } from '~/api/types'
import { api } from '~/api/client'
const Link = resolveComponent('NuxtLink')
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
useHead({ title: t('nav.downloads') })
const tab = ref<'list' | 'find'>('list')
const { data, error, reload } = useLoad(() => api.get<Download[]>('/downloads'))
const visible = useDocumentVisibility()
useIntervalFn(() => { if (visible.value === 'visible' && tab.value === 'list') reload() }, 2000)
const adding = ref(false)
const source = ref<string>()
function add(s?: string) { source.value = s; adding.value = true }
const { busy, act } = useAct()
const removing = shallowRef<Download | null>(null)
const removeOpen = computed({ get: () => !!removing.value, set: (o) => { if (!o) removing.value = null } })
const withFiles = ref(false)
const pause = (d: Download) => act(async () => { await api.post(`/downloads/${d.id}/${d.state === 'paused' || d.state === 'error' ? 'resume' : 'pause'}`); await reload() })
const keep = (d: Download) => act(async () => { await api.post(`/downloads/${d.id}/keep`); await reload() }, t('dl.keeping'))
const remove = () => act(async () => { await api.del(`/downloads/${removing.value!.id}`, withFiles.value ? { files: true } : undefined); removing.value = null; await reload() })
const blocking = shallowRef<Download | null>(null)
const blockOpen = computed({ get: () => !!blocking.value, set: (o) => { if (!o) blocking.value = null } })
const block = () => act(async () => { await api.post(`/downloads/${blocking.value!.id}/block`); blocking.value = null; await reload() }, t('dl.blocked'))
const ui = useUi()
const menu = (d: Download, el: Element) => ui.openMenu(d.name, [
  ...(d.files.length > 1 ? [{ icon: 'ph:list-bullets', label: t(shown.value.has(d.id) ? 'dl.filesHide' : 'dl.files'), act: () => toggle(d.id) }] : []),
  { icon: 'ph:prohibit', label: t('dl.block'), act: () => { blocking.value = d } },
  { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { withFiles.value = false; removing.value = d } },
], el)
const shown = ref(new Set<string>())
const toggle = (id: string) => { const n = new Set(shown.value); if (!n.delete(id)) n.add(id); shown.value = n }
const pct = (a: number, b: number) => (b ? a / b : 0)

const q = ref('')
const kind = ref<'' | 'movie' | 'series'>('')
const asked = ref('')
const { data: found, error: findError, pending: finding, reload: find } = useLoad(async s => (asked.value ? await api.get<{ items: Release[], failed: { indexer: string, error: string }[] }>('/releases', { q: asked.value, kind: kind.value }, s) : null), [asked, kind])
</script>

<template>
  <div class="page--plain">
    <div class="page__head"><h1 class="page__title">{{ $t('nav.downloads') }}</h1>
      <div class="seg" role="radiogroup"><button v-for="x in (['list', 'find'] as const)" :key="x" type="button" role="radio" :aria-checked="tab === x" @click="tab = x">{{ $t(`dl.${x}`) }}</button></div>
      <div class="page__end"><button v-if="data?.length || tab === 'find'" type="button" class="btn btn--ghost btn--sm" @click="add()"><Ic n="ph:plus" /><span>{{ $t('act.add') }}</span></button></div></div>
    <template v-if="tab === 'list'">
      <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
      <StateBlock v-else-if="data && !data.length" :title="$t('dl.empty')" :text="$t('dl.emptyText')"><button type="button" class="btn btn--play" @click="add()"><Ic n="ph:plus" /><span>{{ $t('dl.add') }}</span></button></StateBlock>
      <div v-for="d in data ?? []" v-else :key="d.id" class="dl" :class="{ 'is-paused': d.state === 'paused' }">
        <div class="dl__top">
          <component :is="d.titleId ? Link : 'span'" class="dl__name" :to="d.titleId ? `/title/${d.titleId}` : undefined">{{ d.name }}</component>
          <button v-if="!d.keep" type="button" class="btn btn--text" :disabled="busy" :title="$t('dl.keep')" :aria-label="$t('dl.keep')" @click="keep(d)"><Ic n="ph:download-simple" /><span class="only-desktop">{{ $t('dl.keep') }}</span></button>
          <button v-if="!['done', 'importing', 'watch'].includes(d.state)" type="button" class="icon-btn icon-btn--sm" :disabled="busy" :aria-label="$t(d.state === 'paused' ? 'dl.resume' : d.state === 'error' ? 'act.retry' : 'dl.pause')" @click="pause(d)"><Ic :n="d.state === 'paused' ? 'ph:play' : d.state === 'error' ? 'ph:arrow-clockwise' : 'ph:pause'" /></button>
          <button type="button" class="icon-btn icon-btn--sm" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: d.name })" @click="menu(d, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
        </div>
        <ProgressLine v-if="d.state !== 'done' && d.state !== 'watch'" :value="pct(d.doneBytes, d.sizeBytes)" />
        <p class="dl__meta"><span :class="{ 'text-danger': d.state === 'error' }">{{ d.state === 'error' ? d.error || $t('dl.state.error') : $t(`dl.state.${d.state}`) }}</span><span v-if="d.sizeBytes">{{ d.state === 'done' ? fmt.size(d.sizeBytes) : $t(d.state === 'watch' ? 'dl.held' : 'dl.of', { a: fmt.size(d.doneBytes), b: fmt.size(d.sizeBytes) }) }}</span><template v-if="d.state === 'downloading' || (d.state === 'watch' && d.downBps)"><span>↓ {{ fmt.speed(d.downBps) }}</span><span v-if="d.upBps">↑ {{ fmt.speed(d.upBps) }}</span><span>{{ $t('n.peers', d.peers) }}</span><span v-if="d.etaMs">{{ $t('fmt.left', { time: fmt.runtime(d.etaMs) }) }}</span></template><span v-if="d.keep">{{ d.libraryName }}</span></p>
        <div v-if="shown.has(d.id)" class="files"><div v-for="f in d.files.filter(x => x.selected)" :key="f.index" class="file cursor-default"><span>{{ f.path }}</span><em>{{ Math.floor(pct(f.doneBytes, f.sizeBytes) * 100) }} %</em></div></div>
      </div>
    </template>
    <template v-else>
      <form class="filters" @submit.prevent="asked = q.trim()"><input v-model="q" class="input input--sm min-w-52 flex-1!" type="search" :placeholder="$t('dl.query')" :aria-label="$t('dl.query')"><Pick v-model="kind" :label="$t('dl.kind')" :options="[{ value: '', label: $t('dl.any') }, { value: 'movie', label: $t('nav.movies') }, { value: 'series', label: $t('nav.series') }]" /><button class="btn btn--ghost h-10!" :disabled="!q.trim()"><Ic n="ph:magnifying-glass" /><span>{{ $t('dl.search') }}</span></button></form>
      <ErrorBlock v-if="findError" :error="findError" @retry="find" />
      <p v-else-if="asked && finding" class="field__hint">{{ $t('admin.searching') }}</p>
      <template v-else-if="found">
        <p v-for="f in found.failed" :key="f.indexer" class="err mb-2">{{ f.indexer }}: {{ f.error }}</p>
        <StateBlock v-if="!found.items.length" :title="$t('dl.nothing')" :text="$t('dl.nothingText')" />
        <div class="lines"><div v-for="r in found.items" :key="r.id" class="line"><span class="line__main"><span class="line__name whitespace-normal!">{{ r.title }}</span><span class="line__meta"><Dots :parts="[...pictureOf(r), r.codec && codecName(r.codec), fmt.size(r.sizeBytes), r.studios.join(', '), r.seeders != null && $t('n.seeders', r.seeders), fmt.ago(r.publishedAt), r.indexer]" /></span></span><button type="button" class="icon-btn" :aria-label="$t('dl.start')" @click="add(r.source)"><Ic n="ph:download-simple" /></button></div></div>
      </template>
      <StateBlock v-else :title="$t('dl.findTitle')" :text="$t(auth.isAdmin ? 'dl.findAdmin' : 'dl.findText')"><NuxtLink v-if="auth.isAdmin" class="btn btn--ghost" to="/admin/sources">{{ $t('admin.sources') }}</NuxtLink></StateBlock>
    </template>
    <AddDownload v-model:open="adding" :source="source" @added="tab = 'list'; reload()" />
    <Confirm v-model:open="blockOpen" :title="$t('dl.blockQ')" :text="blocking?.name" :action="$t('dl.block')" :busy="busy" @confirm="block"><p class="state__text mt-3">{{ $t('dl.blockText') }}</p></Confirm>
    <Confirm v-model:open="removeOpen" :title="$t(removing?.keep === false ? 'dl.dropQ' : 'dl.removeQ')" :text="removing?.name" :action="$t('act.delete')" :busy="busy" @confirm="remove"><p v-if="removing?.followed && (removing.state !== 'done' || withFiles)" class="state__text mt-3">{{ $t('dl.followText') }}</p><p v-if="removing?.keep === false" class="state__text mt-3">{{ $t('dl.dropText') }}</p><label v-else-if="removing?.removable" class="file mt-3"><input v-model="withFiles" type="checkbox"><span>{{ $t('dl.withFiles') }}</span></label></Confirm>
  </div>
</template>
