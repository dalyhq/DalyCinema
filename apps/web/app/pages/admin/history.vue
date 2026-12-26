<script setup lang="ts">
import type { SearchEvent } from '~/api/types'
import { api } from '~/api/client'
const route = useRoute()
const { t } = useI18n()
const fmt = useFmt()
const titleId = computed(() => route.query.titleId as string | undefined)
const { data, error, reload } = useLoad(s => api.get<SearchEvent[]>('/admin/history', { titleId: titleId.value }, s), [titleId])
const kind = ref<'' | SearchEvent['kind']>('')
const KINDS = ['taken', 'upgraded', 'found', 'failed', 'blocked'] as const
const ICONS: Record<SearchEvent['kind'], string> = { taken: 'ph:download-simple', upgraded: 'ph:trend-up', found: 'ph:magnifying-glass', failed: 'ph:warning-circle', blocked: 'ph:prohibit' }
const list = computed(() => (data.value ?? []).filter(e => !kind.value || e.kind === kind.value))
const options = computed(() => [{ value: '' as const, label: t('history.all') }, ...KINDS.map(k => ({ value: k, label: t(`history.kind.${k}`) }))])
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.history') }}</h1><div v-if="data?.length" class="page__end"><Pick v-model="kind" :label="$t('history.what')" :options="options" neutral="" /></div></div>
    <p class="sect__lead">{{ $t('history.note') }}</p>
    <NuxtLink v-if="titleId" class="chip mb-4" to="/admin/history">{{ data?.[0]?.title ?? $t('history.one') }}<Ic n="ph:x" /></NuxtLink>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !list.length" icon="ph:clock-counter-clockwise" :title="$t('history.empty')" :text="$t('history.emptyText')" />
    <div v-else class="lines"><div v-for="(e, i) in list" :key="i" class="line items-start!"><Ic class="line__ic mt-0.5" :n="ICONS[e.kind]" /><span class="line__main"><span class="line__name whitespace-normal!">{{ $t(`history.said.${e.kind}`, { title: e.title }) }}</span><span class="line__meta text-fg-2!">{{ e.reason }}</span><span class="line__meta wrap-anywhere"><Dots :parts="[e.release, e.indexer]" /></span></span><span class="line__meta flex-none">{{ fmt.ago(e.at) }}</span></div></div>
  </div>
</template>
