<script setup lang="ts">
import type { Invite } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const route = useRoute()
const { data, error, reload } = useLoad(() => api.get<Invite[]>('/admin/invites'))
const { data: presets } = usePresets()
const { busy, act } = useAct()
const making = ref(false)
watch(() => route.query.new, (n) => { if (n) { making.value = true; navigateTo({ query: {} }, { replace: true }) } }, { immediate: true })
const over = (i: Invite) => (i.uses != null && i.used >= i.uses) || (!!i.expiresAt && Date.parse(i.expiresAt) < Date.now())
/** Набор, который дал бы такой же доступ */
const like = (i: Invite) => presets.value?.find(p => JSON.stringify(accessOf(p)) === JSON.stringify(accessOf(i)))?.name
const auth = useAuth()
const what = (i: Invite) => [like(i) ?? (waysHere(auth.downloadsOn, auth.requestsOn).length ? t(`way.short.${wayHere(i, auth.downloadsOn, auth.requestsOn)}`) : t('role.viewer')), i.accessDays && t('inv.gives', i.accessDays), i.uses ? t('inv.used', { a: i.used, b: i.uses }) : t('inv.usedAny', { n: i.used })]
const revoking = shallowRef<Invite | null>(null)
const open = computed({ get: () => !!revoking.value, set: (o) => { if (!o) revoking.value = null } })
const revoke = () => act(async () => { await api.del(`/admin/invites/${revoking.value!.id}`); revoking.value = null; await reload() }, t('inv.revoked'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.page.invites') }}</h1><div v-if="data?.length" class="page__end"><button type="button" class="btn btn--ghost btn--sm" @click="making = true"><Ic n="ph:plus" /><span>{{ $t('inv.act') }}</span></button></div></div>
    <p v-if="data?.length" class="sect__lead">{{ $t('inv.lead') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:ticket" :title="$t('inv.none')" :text="$t('inv.lead')"><button type="button" class="btn btn--play" @click="making = true"><Ic n="ph:user-plus" /><span>{{ $t('ppl.invite') }}</span></button></StateBlock>
    <div v-else class="lines"><div v-for="i in data ?? []" :key="i.id" class="line" :class="{ 'is-off': over(i) }"><Ic class="line__ic" n="ph:ticket" /><span class="line__main"><span class="line__name">{{ i.name || $t('inv.noName', { date: fmt.date(i.createdAt) }) }}</span><span class="line__meta"><Dots :parts="[...what(i), over(i) ? $t('inv.over') : i.expiresAt ? $t('ppl.until', { date: fmt.date(i.expiresAt) }) : $t('inv.noEnd')]" /></span><span v-if="i.people.length" class="line__meta text-fg-2!">{{ $t('inv.came') }} <template v-for="(x, n) in i.people" :key="x.id"><template v-if="n">, </template><NuxtLink class="link" :to="`/admin/people/${x.id}`">{{ x.name }}</NuxtLink></template></span></span><button type="button" class="btn btn--text" @click="revoking = i">{{ $t(over(i) ? 'act.delete' : 'inv.revoke') }}</button></div></div>
    <InviteDialog v-model:open="making" :presets="presets ?? []" @done="reload" />
    <Confirm v-model:open="open" :title="$t('inv.revokeQ')" :text="$t('inv.revokeText')" :action="$t('inv.revoke')" :busy="busy" @confirm="revoke" />
  </div>
</template>
