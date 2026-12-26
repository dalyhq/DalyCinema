<script setup lang="ts">
import type { BlockedRelease } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const { data, error, reload } = useLoad(() => api.get<BlockedRelease[]>('/admin/blocklist'))
const { busy, act } = useAct()
const clearing = ref(false)
const clear = () => act(async () => { await api.del('/admin/blocklist'); clearing.value = false; await reload() }, t('block.cleared'))
const free = (b: BlockedRelease) => act(async () => { await api.del(`/admin/blocklist/${b.id}`); await reload() }, t('block.freed'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.blocklist') }}</h1><div v-if="(data?.length ?? 0) > 1" class="page__end"><button type="button" class="btn btn--text" @click="clearing = true">{{ $t('block.clear') }}</button></div></div>
    <p class="sect__lead">{{ $t('block.note') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:prohibit" :title="$t('block.empty')" :text="$t('block.emptyText')" />
    <div v-else class="lines"><div v-for="b in data ?? []" :key="b.id" class="line"><span class="line__main"><span class="line__name whitespace-normal! wrap-anywhere">{{ b.name }}</span><span class="line__meta"><Dots :parts="[b.reason, fmt.ago(b.at)]" /></span></span><button type="button" class="btn btn--text" :disabled="busy" @click="free(b)">{{ $t('block.free') }}</button></div></div>
    <Confirm v-model:open="clearing" :title="$t('block.clearQ')" :text="$t('block.clearText')" :action="$t('block.clear')" :busy="busy" @confirm="clear" />
  </div>
</template>
