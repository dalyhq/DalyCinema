<script setup lang="ts">
import type { PersonDetails, TitleRequest } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const auth = useAuth()
const ui = useUi()
const inbox = useInbox()
useHead({ title: t('nav.requests') })
const { data, error, reload } = useLoad(() => api.get<TitleRequest[]>('/requests'))
const { busy, approve, decline, cancel } = useFollow()
const waits = computed(() => (data.value ?? []).filter(r => r.state === 'pending'))
const rest = computed(() => (data.value ?? []).filter(r => r.state !== 'pending'))
const groups = computed(() => [{ id: 'pending', items: waits.value }, { id: 'done', items: rest.value }].filter(g => g.items.length))
const refresh = () => Promise.all([reload(), inbox.refresh()])

const done = async (ok: Promise<boolean>) => { if (await ok) { await refresh(); return true } }
const refusing = shallowRef<TitleRequest | null>(null)
const refuseOpen = computed({ get: () => !!refusing.value, set: (o) => { if (!o) refusing.value = null } })
const why = ref('')
async function refuse() { if (await done(decline(refusing.value!, why.value))) refusing.value = null }
// Чтобы не решать за человека каждый раз, администратор может сразу открыть ему выбор раздач
const people = usePeopleActions(refresh)
async function trust(r: TitleRequest) { const p = await api.get<PersonDetails>(`/admin/users/${r.user.id}`).catch((e) => { ui.toast(fmt.error(e)) }); if (p) await people.let({ ...p, ...accessOf(p) }, 'self') }
const menu = (r: TitleRequest, el: Element) => ui.openMenu(r.title.title, [
  { icon: 'ph:play', label: t('request.approveWatch'), act: () => { done(approve(r, 'watch')) } },
  { icon: 'ph:chat-teardrop-text', label: t('request.declineWhy'), act: () => { why.value = ''; refusing.value = r } },
  ...(auth.isAdmin && r.user.id !== auth.me?.id ? [{ icon: 'ph:magnifying-glass', label: t('way.trust', { name: r.user.name }), act: () => { trust(r) } }] : []),
], el)
const what = (r: TitleRequest) => (r.title.kind === 'movie' ? fmt.kind(r.title) : r.seasons?.length ? t('request.some', { list: ranges(r.seasons) }) : t('request.all'))
</script>

<template>
  <div class="page--plain page--narrow">
    <div class="page__head"><h1 class="page__title">{{ $t('nav.requests') }}</h1></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data" class="lines" aria-busy="true"><div v-for="n in 4" :key="n" class="line"><span class="sk h-[72px] w-12" /><span class="line__main gap-2!"><span class="sk h-4 w-2/5" /><span class="sk h-3 w-1/4" /></span></div></div>
    <StateBlock v-else-if="!data.length" :title="$t('request.empty')" :text="$t(auth.canApprove ? 'request.emptyAll' : 'request.emptyMine')"><NuxtLink v-if="!auth.canApprove" class="btn btn--ghost" to="/search"><Ic n="ph:magnifying-glass" /><span>{{ $t('nav.search') }}</span></NuxtLink></StateBlock>
    <section v-for="g in groups" v-else :key="g.id" class="sect">
      <h2 v-if="groups.length > 1 || auth.canApprove" class="sect__title mb-3">{{ $t(`request.group.${g.id}`) }}</h2>
      <div class="lines"><div v-for="r in g.items" :key="r.id" class="line line--req">
        <NuxtLink class="req" :to="`/title/${r.title.id}`">
          <span class="req__img"><Art :src="r.title.poster ?? r.title.backdrop" :w="120" title="" /></span>
          <span class="line__main"><span class="line__name">{{ r.title.title }}</span>
            <span class="line__meta"><Dots :parts="[what(r), auth.canApprove && r.user.name, fmt.ago(r.createdAt)]" /></span>
            <span v-if="r.note" class="line__meta text-fg-2!">«{{ r.note }}»</span>
            <span v-if="r.state !== 'pending'" class="line__meta"><Dots :parts="[$t(`request.state.${r.state}`), r.reason]" /></span></span>
        </NuxtLink>
        <span v-if="r.state === 'pending'" class="line__end">
          <template v-if="auth.canApprove"><button type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="done(approve(r))"><Ic n="ph:check" /><span>{{ $t('request.approve') }}</span></button><button type="button" class="btn btn--text" :disabled="busy" @click="done(decline(r))">{{ $t('request.decline') }}</button><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: r.title.title })" @click="menu(r, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></template>
          <button v-else type="button" class="btn btn--text" :disabled="busy" @click="done(cancel(r))">{{ $t('request.cancel') }}</button>
        </span>
      </div></div>
    </section>
    <Modal v-model:open="refuseOpen" :title="$t('request.declineTitle', { title: refusing?.title.title })"><form class="form" @submit.prevent="refuse"><label class="field"><span class="field__label">{{ $t('request.why') }}</span><input v-model="why" class="input" maxlength="300"></label><div class="form__actions"><button class="btn btn--ghost" :disabled="busy">{{ $t('request.decline') }}</button></div></form></Modal>
  </div>
</template>
