<script setup lang="ts">
import type { PersonPlugins } from '~/api/types'
import { api } from '~/api/client'
// Плагины и компьютеры человека глазами администратора: что стоит, работает ли и что с этим можно сделать. Введённого человеком здесь нет
const props = defineProps<{ id: string, name: string }>()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const { busy, act } = useAct()
const base = computed(() => `/admin/users/${props.id}`)
const { data, error, reload } = useLoad(s => api.get<PersonPlugins>(`${base.value}/plugins`, undefined, s))
type One = PersonPlugins['plugins'][number]
const own = computed(() => data.value?.plugins.filter(p => p.own) ?? [])
const common = computed(() => data.value?.plugins.filter(p => !p.own) ?? [])
const mood = (p: One) => accountMood({ own: p.own, enabled: p.enabled, needsAccount: p.personal, account: { way: null, state: p.state } })
const facts = (p: One) => [p.lastError ? null : t(`acct.mood.${mood(p)}`), !p.lastError && p.lastOkAt && t('admin.okAgo', { ago: fmt.ago(p.lastOkAt) }), p.watching && t('trial.tells'), p.ownAgent && t('ppl.viaOwn'), p.own && !!p.calls && t(p.failures ? 'ppl.callsBad' : 'ppl.calls', { n: p.calls, bad: p.failures })]
const toggle = (p: One, enabled: boolean) => act(async () => { await api.patch(`${base.value}/plugins/${p.id}`, { enabled }); await reload() })
const leaving = shallowRef<{ path: string, name: string, kind: 'own' | 'account' | 'agent' } | null>(null)
const asking = computed({ get: () => !!leaving.value, set: (o) => { if (!o) leaving.value = null } })
const drop = () => act(async () => { await api.del(`${base.value}/${leaving.value!.path}`); leaving.value = null; await reload() })
const ask = (p: One) => { leaving.value = { path: `plugins/${p.id}`, name: p.name, kind: p.own ? 'own' : 'account' } }
const menu = (p: One, el: Element) => ui.openMenu(p.name, [
  { icon: p.enabled ? 'ph:pause' : 'ph:play', label: t(p.enabled ? 'ppl.plugOff' : 'ppl.plugOn'), act: () => { toggle(p, !p.enabled) } },
  { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => ask(p) },
], el)
</script>

<template>
  <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="data">
    <section class="sect mt-0!"><h2 class="sect__title">{{ $t('ppl.plugOwn') }}</h2><p class="sect__lead">{{ $t(own.length ? 'ppl.plugOwnNote' : 'ppl.plugOwnNone') }}</p>
      <div v-if="own.length" class="lines"><div v-for="p in own" :key="p.id" class="line" :class="{ 'is-off': !p.enabled }"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="32" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="[$t('plugin.version', { v: p.version }), ...facts(p)]" /></span><span v-if="p.lastError" class="line__meta whitespace-normal! text-danger! wrap-anywhere">{{ p.lastError }}</span></span><button type="button" class="icon-btn" :disabled="busy" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu(p, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
    </section>
    <section class="sect"><h2 class="sect__title">{{ $t('ppl.plugAccounts') }}</h2><p class="sect__lead">{{ $t(common.length ? 'ppl.plugAccountsNote' : 'ppl.plugAccountsNone') }}</p>
      <div v-if="common.length" class="lines"><div v-for="p in common" :key="p.id" class="line"><PluginIcon :icon="p.icon" :ability="mainAbility(p.provides)" :size="32" /><span class="line__main"><NuxtLink class="line__name" :to="`/admin/plugins/${p.id}`">{{ p.name }}</NuxtLink><span class="line__meta"><Dots :parts="facts(p)" /></span><span v-if="p.lastError" class="line__meta whitespace-normal! text-danger! wrap-anywhere">{{ p.lastError }}</span></span><button type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('acct.leave')}: ${p.name}`" @click="ask(p)">{{ $t('acct.leave') }}</button></div></div>
    </section>
    <section class="sect"><h2 class="sect__title">{{ $t('ppl.computers') }}</h2><p v-if="!data.computers.length" class="sect__lead">{{ $t('ppl.computersNone') }}</p>
      <div v-else class="lines mt-3"><div v-for="c in data.computers" :key="c.id" class="line"><Ic class="line__ic" :n="c.online ? 'ph:laptop' : 'ph:cloud-slash'" /><span class="line__main"><span class="line__name">{{ c.name }}</span><span class="line__meta"><Dots :parts="[c.online ? $t('ownAgent.online') : c.lastSeenAt ? $t('ownAgent.seen', { ago: fmt.ago(c.lastSeenAt) }) : $t('ownAgent.fresh'), osName(c.os), c.version && $t('ownAgent.version', { v: c.version })]" /></span></span><button type="button" class="btn btn--text" :disabled="busy" :aria-label="`${$t('ownAgent.off')}: ${c.name}`" @click="leaving = { path: `agents/${c.id}`, name: c.name, kind: 'agent' }">{{ $t('ownAgent.off') }}</button></div></div>
    </section>
    <Confirm v-model:open="asking" :title="$t(leaving?.kind === 'own' ? 'ppl.plugDropQ' : 'ppl.plugLeaveQ', { name: leaving?.name })" :text="$t(`ppl.plugText.${leaving?.kind ?? 'own'}`, { name })" :action="$t(leaving?.kind === 'own' ? 'act.delete' : 'acct.leave')" :busy="busy" @confirm="drop" />
  </div>
</template>
