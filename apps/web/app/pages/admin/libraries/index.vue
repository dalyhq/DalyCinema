<script setup lang="ts">
import type { Library } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const route = useRoute()
// Прежний адрес «добавить»
if (route.query.add) navigateTo('/admin/libraries/new', { replace: true })
const { data, error, reload } = useLoad(() => api.get<Library[]>('/admin/libraries'))
useIntervalFn(() => { if (data.value?.some(l => l.scanning)) reload() }, 2000)
const { busy, act } = useAct()
const scan = (l: Library) => act(async () => { await api.post(`/admin/libraries/${l.id}/scan`); await reload() }, t('lib.scanStarted', { name: l.name }))
const scanAll = () => act(async () => { await Promise.all(data.value!.filter(l => l.enabled && !l.scanning).map(l => api.post(`/admin/libraries/${l.id}/scan`))); await reload() }, t('lib.scanAllStarted'))
const where = (l: Library) => { const p = libraryPaths(l); return p.length > 1 ? `${p[0]} ${t('lib.andMore', { n: p.length - 1 })}` : p[0] }
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.libraries') }}</h1><div v-if="data?.length" class="page__end"><button v-if="data.length > 1" type="button" class="btn btn--text btn--sm" :disabled="busy" @click="scanAll"><Ic n="ph:arrow-clockwise" /><span>{{ $t('lib.scanAll') }}</span></button><NuxtLink class="btn btn--ghost btn--sm" to="/admin/libraries/new"><Ic n="ph:folder-plus" /><span>{{ $t('act.add') }}</span></NuxtLink></div></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:folder-plus" :title="$t('empty.first')" :text="$t('empty.firstText')"><NuxtLink class="btn btn--play" to="/admin/libraries/new"><Ic n="ph:folder-plus" /><span>{{ $t('empty.add') }}</span></NuxtLink></StateBlock>
    <div v-else class="lines"><div v-for="l in data ?? []" :key="l.id" class="line"><Ic class="line__ic" :n="LIBRARY_ICONS[l.kind]" /><NuxtLink class="line__main" :to="`/admin/libraries/${l.id}`"><span class="line__name">{{ l.name }}</span><span class="line__meta line__meta--path">{{ where(l) }}</span><span class="line__meta"><Dots :parts="[!l.enabled && $t('lib.off'), $t('n.titles', l.titleCount), $t('n.files', l.fileCount), l.scanning ? null : l.lastScanAt ? $t('admin.scanned', { ago: fmt.ago(l.lastScanAt) }) : $t('admin.neverScanned')]" /></span></NuxtLink><span v-if="l.scanning" class="line__meta flex items-center gap-2" role="status"><Ic n="ph:circle-notch" class="spin" /><span class="lib__busy">{{ $t('admin.scanning') }}</span></span><button v-else type="button" class="icon-btn" :title="$t('admin.scan')" :aria-label="`${$t('admin.scan')}: ${l.name}`" :disabled="busy" @click="scan(l)"><Ic n="ph:arrow-clockwise" /></button><NuxtLink class="icon-btn" :to="`/admin/libraries/${l.id}`" :aria-label="`${$t('act.edit')}: ${l.name}`"><Ic n="ph:caret-right" /></NuxtLink></div></div>
  </div>
</template>
