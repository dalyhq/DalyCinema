<script setup lang="ts">
import type { OwnAgents, OwnComputer } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Свои компьютеры человека: через них плагины ходят от его имени. Рядом — на связи ли общий
const { t } = useI18n()
const fmt = useFmt()
const { s, save } = useSettings()
const { busy, act } = useAct()
const { data, error, reload } = useLoad(() => api.get<OwnAgents>('/me/agents'))
const { old } = useOldServer(error)
const visible = useDocumentVisibility()
useIntervalFn(() => { if (visible.value === 'visible' && !(error.value instanceof ApiFailure)) reload() }, 5000)

const adding = ref(false)
/** Подключают один раз — в DalyHub, а здешние остаются запасными */
const hub = computed(() => data.value?.hub ?? null)
const full = computed(() => !hub.value && !!data.value && data.value.computers.length >= data.value.max)
const only = computed({ get: () => !!s.value.onlyOwnAgent, set: (v) => { save({ onlyOwnAgent: v }) } })
const mainId = computed(() => data.value?.computers.find(c => c.main)?.id ?? '')
const choices = computed(() => [{ value: '', label: t('ownAgent.auto') }, ...(data.value?.computers ?? []).map(c => ({ value: c.id, label: c.name }))])
const choose = (id: string) => act(async () => { await api.patch(`/me/agents/${id || mainId.value}`, { main: !!id }); await reload() })
const facts = (c: OwnComputer) => [c.online ? t('ownAgent.online') : c.lastSeenAt ? t('ownAgent.seen', { ago: fmt.ago(c.lastSeenAt) }) : t('ownAgent.fresh'), osName(c.os), c.version && t('ownAgent.version', { v: c.version }), c.online && c.tookMs != null && t('ownAgent.ms', { n: c.tookMs })]

const leaving = ref<OwnComputer | null>(null)
const asking = computed({ get: () => !!leaving.value, set: (o) => { if (!o) leaving.value = null } })
const drop = (c: OwnComputer) => act(async () => { await api.del(`/me/agents/${c.id}`); leaving.value = null; await reload() }, t('ownAgent.gone', { name: c.name }))
const shared = computed(() => { const x = data.value?.shared; return !x ? null : x.online ? t('ownAgent.sharedOn') : x.lastSeenAt ? t('ownAgent.sharedSeen', { ago: fmt.ago(x.lastSeenAt) }) : t('ownAgent.sharedOff') })
</script>

<template>
  <ErrorBlock v-if="error && !old && !data" :error="error" @retry="reload" />
  <section v-if="data && (data.allowed || hub || data.computers.length || only)" id="set-computers" class="sect"><h2 class="sect__title">{{ $t('ownAgent.mine') }}</h2><p v-if="!data.computers.length" class="sect__lead">{{ $t('ownAgent.lead') }}</p>
    <HubComputer v-if="hub" class="mt-3 mb-0! border-b-0!" :hub="hub" />
    <h3 v-if="hub && data.computers.length" class="access__title">{{ $t('hub.oldComputers') }}</h3>
    <div v-if="data.computers.length" class="lines mt-3"><div v-for="c in data.computers" :key="c.id" class="line"><Ic class="line__ic" :n="c.online ? 'ph:laptop' : 'ph:cloud-slash'" /><span class="line__main"><span class="line__name">{{ c.name }}</span><span class="line__meta"><Dots :parts="facts(c)" /></span></span><button type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('ownAgent.off')}: ${c.name}`" @click="leaving = c">{{ $t('ownAgent.off') }}</button></div></div>
    <SetRow v-if="data.computers.length > 1" id="mainComputer" :name="$t('ownAgent.main')" :note="$t('ownAgent.mainNote')"><Pick :model-value="mainId" :options="choices" :label="$t('ownAgent.main')" @update:model-value="choose" /></SetRow>
    <SetRow v-if="data.computers.length || hub?.computer || only" id="onlyComputer" :name="$t('ownAgent.only')" :note="$t('ownAgent.onlyNote')"><Toggle v-model="only" :label="$t('ownAgent.only')" /></SetRow>
    <SetRow v-if="shared" id="sharedComputer" :name="$t('ownAgent.shared')" :note="shared"><Ic class="line__ic" :n="data.shared!.online ? 'ph:house-line' : 'ph:cloud-slash'" /></SetRow>
    <p v-if="full" class="field__hint mt-4">{{ $t('ownAgent.full', { n: data.max }) }}</p>
    <button v-else-if="data.allowed && !hub" type="button" class="btn btn--ghost mt-4" @click="adding = true"><Ic n="ph:plus" /><span>{{ $t('ownAgent.add') }}</span></button>
    <Modal v-model:open="adding" :title="$t('ownAgent.add')" wide><ConnectComputer :state="data" :reload="reload" @done="adding = false" /></Modal>
    <Confirm v-model:open="asking" :title="$t('ownAgent.offQ', { name: leaving?.name })" :text="$t('ownAgent.offText')" :action="$t('ownAgent.off')" :busy="busy" @confirm="leaving && drop(leaving)" />
  </section>
</template>
