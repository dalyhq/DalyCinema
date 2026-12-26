<script setup lang="ts">
import type { Feed, Flow, People, PersonRow } from '~/api/types'
import { api } from '~/api/client'
// Журнал передачи: у кого и почему шло рывками
const route = useRoute()
const fmt = useFmt()
const user = ref((route.query.user as string | undefined) ?? '')
const bad = ref<'' | '1'>('')
const ask = computed(() => ({ user: user.value, bad: bad.value ? 'true' : undefined }))
const { data, error, pending, reload } = useLoad(s => api.get<Feed<Flow>>('/admin/flow', ask.value, s), [ask])
const { old } = useOldServer(error)
const { data: people } = useLoad(async (): Promise<PersonRow[]> => toPeople(await api.get<People>('/admin/users')).items)
const items = shallowRef<Flow[]>([])
const next = ref<string | null>(null)
watch(data, (d) => { items.value = d?.items ?? []; next.value = d?.next ?? null })
const { busy, act } = useAct()
const older = () => act(async () => { const d = await api.get<Feed<Flow>>('/admin/flow', { ...ask.value, before: next.value }); items.value = [...items.value, ...d.items]; next.value = d.next })
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.flow') }}</h1></div>
    <p class="sect__lead">{{ $t('flow.note') }}</p>
    <StateBlock v-if="old" icon="ph:pulse" :title="$t('ovw.old')" :text="$t('ovw.oldText')" />
    <template v-else>
      <div class="mb-6 flex flex-wrap gap-2"><Pick v-model="user" :label="$t('srv.who')" :options="[{ value: '', label: $t('srv.anyone') }, ...(people ?? []).map(p => ({ value: p.id, label: p.name }))]" neutral="" /><Pick v-model="bad" :label="$t('flow.which')" :options="[{ value: '' as const, label: $t('flow.all') }, { value: '1' as const, label: $t('flow.bad') }]" neutral="" /></div>
      <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
      <StateBlock v-else-if="data && !items.length && !pending" icon="ph:pulse" :title="$t(user || bad ? 'filter.nothing' : 'flow.empty')" :text="user || bad ? undefined : $t('flow.emptyText')" />
      <div v-else class="lines"><NuxtLink v-for="f in items" :key="f.id" class="line" :to="`/admin/flow/${f.id}`"><Ic class="line__ic" :n="worstOf(f) ? 'ph:warning-circle' : 'ph:check-circle'" />
        <span class="line__main"><span class="line__name">{{ f.userName }}<template v-if="f.title"> · {{ f.title }}</template><template v-if="f.episode"> · {{ f.episode }}</template></span>
          <span class="line__meta"><Dots :parts="[f.device ?? f.platform, fmt.ago(f.lastAt), fmt.runtime(Date.parse(f.lastAt) - Date.parse(f.startedAt))]" /></span>
          <FlowVerdict :f="f" /></span><Ic n="ph:caret-right" class="line__go" /></NuxtLink></div>
      <button v-if="next" type="button" class="btn btn--ghost mt-5" :disabled="busy" @click="older">{{ $t('srv.older') }}</button>
    </template>
  </div>
</template>
