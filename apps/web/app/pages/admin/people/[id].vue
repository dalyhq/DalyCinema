<script setup lang="ts">
import type { DeviceSession, PersonDetails, PersonPatch, TitleCard } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const board = useAdmin()
const route = useRoute()
const id = String((route.params as { id: string }).id)
const { data: p, error, reload } = useLoad(async (s) => { const r = await api.get<PersonDetails>(`/admin/users/${id}`, { tz: myZone() }, s); return { ...r, ...accessOf(r), roles: r.roles } })
useHead({ title: () => p.value?.name ?? t('adm.group.people') })
const refresh = () => { board.refresh(); return reload() }
const { data: presets } = usePresets()
const { busy, act, give, block, patch } = usePeopleActions(refresh)
const self = computed(() => id === auth.me?.id)
const isAdmin = computed(() => !!p.value?.roles.includes('admin'))

const TABS = ['access', 'activity', 'plugins', 'devices', 'eyes'] as const
const tab = ref(TABS.find(x => x === route.query.tab) ?? 'access')
watch(tab, x => navigateTo({ query: x === 'access' ? {} : { tab: x } }, { replace: true }))

/** Правка поля: показываем сразу, сервер подтверждает */
async function change(body: PersonPatch) {
  await patch(id, body)
  await refresh()
}
const today = dayOf(new Date().toISOString())
const until = computed(() => (p.value?.accessUntil ? dayOf(p.value.accessUntil) : null))

const making = ref(false)
const makeAdmin = () => act(async () => { await change({ roles: ['viewer', 'downloader', 'admin'] }); making.value = false })
const removing = ref(false)
const remove = () => act(async () => { await api.del(`/admin/users/${id}`); board.refresh(); await navigateTo('/admin/people', { replace: true }) }, t('ppl.removed'))
const closing = ref(false)
const signOut = (s: DeviceSession) => act(async () => { await api.del(`/admin/users/${id}/sessions/${s.id}`); await reload() }, t('settings.deviceGone', { name: s.name }))
const outAll = ref(false)
const relink = ref(false)
const signOutAll = () => act(async () => { await api.del(`/admin/users/${id}/sessions`); outAll.value = false; await reload() }, t('ppl.outDone'))

const days = computed(() => (p.value?.stats.days ?? []).map((d, i, all) => ({ key: d.date, value: d.ms, name: fmt.date(d.date, { weekday: 'short', day: 'numeric', month: 'long' }), tick: i % 7 === (all.length - 1) % 7 ? fmt.date(d.date, { day: 'numeric', month: 'short' }) : '', text: d.ms ? fmt.runtime(d.ms) : t('ppl.notWatched') })))
const month = computed(() => (p.value?.stats.days ?? []).reduce((n, d) => n + d.ms, 0))

/* Глазами человека */
const q = ref('')
const asked = refDebounced(q, 250)
const eyes = computed(() => tab.value === 'eyes')
const { data: seen, error: seenError, reload: reSee } = useLoad(async s => (eyes.value ? await api.get<TitleCard[]>(`/admin/users/${id}/visible`, { q: asked.value }, s) : null), [asked, eyes])

const menu = (el: Element) => ui.openMenu(p.value!.name, [
  { icon: 'ph:sign-out', label: t('ppl.outAll'), act: () => { outAll.value = true } },
  ...(self.value ? [] : [
    ...(auth.methods?.accounts ? [{ icon: 'ph:key', label: t('signin.linkAct'), act: () => { relink.value = true } }] : []),
    ...(p.value!.status === 'blocked' ? [] : [{ icon: 'ph:prohibit', label: t('ppl.block'), act: () => { closing.value = true } }]),
    { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { removing.value = true } },
  ]),
], el)
const missing = computed(() => error.value instanceof ApiFailure && error.value.status === 404)
</script>

<template>
  <div>
    <StateBlock v-if="missing && !p" icon="ph:user" :title="$t('ppl.noSuch')"><NuxtLink class="btn btn--ghost" to="/admin/people">{{ $t('adm.page.people') }}</NuxtLink></StateBlock>
    <ErrorBlock v-else-if="error && !p" :error="error" @retry="reload" />
    <template v-if="p">
      <header class="who2"><span class="who2__img"><Face :name="p.name" :src="p.avatarUrl" /></span><div class="who2__main"><h1 class="page__title page__title--keep">{{ p.name }}</h1><p class="line__meta"><Dots :parts="[p.email ?? p.login, p.nowPlaying ? $t('ppl.watchesNow', { title: p.nowPlaying }) : p.lastSeenAt ? $t('ppl.seen', { ago: fmt.ago(p.lastSeenAt) }) : $t('ppl.never'), p.createdAt && $t('ppl.since', { date: fmt.date(p.createdAt, { day: 'numeric', month: 'long', year: 'numeric' }) }), p.invitedBy && $t('ppl.by', { name: p.invitedBy })]" /></p></div><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></header>
      <div v-if="p.hubClosed" class="notice2"><Ic n="ph:prohibit" /><div class="notice2__main"><b>{{ $t('ppl.is.blocked') }}</b><span>{{ $t('hub.closed') }}</span></div></div>
      <div v-else-if="p.status !== 'active'" class="notice2"><Ic :n="p.status === 'waiting' ? 'ph:hourglass' : 'ph:prohibit'" /><div class="notice2__main"><b>{{ $t(`ppl.is.${p.status}`) }}</b><span>{{ $t(`ppl.isText.${p.status}`) }}</span></div>
        <span v-if="p.status === 'waiting'" class="chips" role="group" :aria-label="$t('ppl.admitAs', { name: p.name })"><button v-for="x in presets ?? []" :key="x.id" type="button" class="chip" :disabled="busy" @click="give(p, x)">{{ x.name }}</button></span>
        <button v-else-if="p.status === 'blocked'" type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="block(p, false)">{{ $t('ppl.unblock') }}</button>
        <button v-else type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="act(() => change({ accessUntil: null }))">{{ $t('ppl.forever') }}</button></div>
      <div class="seg -ml-3 who2__tabs" role="radiogroup" :aria-label="$t('title.sections')"><button v-for="x in TABS" :key="x" type="button" role="radio" :aria-checked="tab === x" @click="tab = x">{{ $t(`ppl.tab.${x}`) }}</button></div>

      <div v-if="tab === 'access'">
        <p v-if="isAdmin" class="sect__lead">{{ $t('ppl.adminNote') }}</p>
        <template v-else><div v-if="p.status !== 'waiting'" class="set"><span class="set__main"><span class="set__name">{{ $t('ppl.fromPreset') }}</span><span class="set__note">{{ $t('ppl.fromPresetNote') }}</span></span><span class="chips"><button v-for="x in presets ?? []" :key="x.id" type="button" class="chip" :disabled="busy" @click="give(p, x)">{{ x.name }}</button></span></div>
          <p v-if="p.hubMaxAge != null" class="sect__lead">{{ $t('hub.ageNote', { n: p.hubMaxAge }) }}</p>
          <AccessFields :value="p" :apply="change" /></template>
        <section class="sect"><h2 class="sect__title mb-2">{{ $t('ppl.account') }}</h2>
          <AutoRow v-if="!isAdmin" :name="$t('ppl.untilName')" :note="until ? $t('ppl.untilNote') : $t('ppl.untilNone')" kind="date" :value="until" :min-date="today" :save="v => change({ accessUntil: v ? dayEnd(String(v)) : null })" />
          <AutoRow :name="$t('ppl.note')" :note="$t('ppl.noteNote')" kind="long" :value="p.note" :save="v => change({ note: v as string | null })" />
          <div class="set"><span class="set__main"><span class="set__name">{{ $t('role.admin') }}</span><span class="set__note">{{ $t(p.idpAdmin ? 'admin.idpAdmin' : self ? 'ppl.selfAdmin' : 'ppl.adminWhat') }}</span></span><Toggle :model-value="isAdmin" :label="$t('role.admin')" :disabled="busy || p.idpAdmin || self" @update:model-value="$event ? making = true : act(() => change({ roles: ['viewer', 'downloader'] }))" /></div>
        </section>
      </div>

      <div v-else-if="tab === 'activity'">
        <section v-if="p.playing.length" class="sect mt-0!"><h2 class="sect__title mb-2">{{ $t('ovw.playing') }}</h2><div class="lines"><PlayingRow v-for="x in p.playing" :key="x.id" :p="x" own @stopped="refresh" /></div></section>
        <section class="sect" :class="{ 'mt-0!': !p.playing.length }"><div class="nums"><div><div class="num__v">{{ fmt.runtime(month) || '0' }}</div><div class="num__l">{{ $t('ppl.in30') }}</div></div><div><div class="num__v">{{ fmt.runtime(p.stats.totalMs) || '0' }}</div><div class="num__l">{{ $t('ppl.inAll') }}</div></div><div><div class="num__v">{{ p.stats.titles }}</div><div class="num__l">{{ $t('ppl.titles', p.stats.titles) }}</div></div><div v-if="auth.downloadsOn"><div class="num__v">{{ p.downloads.count }}</div><div class="num__l">{{ $t('ppl.saved', { size: fmt.size(p.downloads.bytes) }) }}</div></div></div>
          <BarChart v-if="month" class="mt-8" :label="$t('ppl.byDays')" :points="days" /></section>
        <section v-if="p.stats.topGenres.length" class="sect"><h2 class="sect__title mb-2">{{ $t('ppl.genres') }}</h2><div v-for="g in p.stats.topGenres" :key="g.name" class="hbar"><span>{{ g.name }}</span><span class="hbar__t"><i :style="{ width: `${g.share * 100}%` }" /></span><span class="hbar__v">{{ Math.round(g.share * 100) }} %</span></div></section>
        <section v-if="auth.requestsOn" class="sect"><h2 class="sect__title mb-2">{{ $t('ppl.reqTitle') }}</h2><p class="line__meta"><Dots :parts="[$t('ppl.req.approved', { n: p.requests.approved }), $t('ppl.req.pending', { n: p.requests.pending }), $t('ppl.req.declined', { n: p.requests.declined })]" /> <NuxtLink v-if="p.requests.pending" class="link ml-2" to="/requests">{{ $t('ppl.toRequests') }}</NuxtLink></p></section>
        <section class="sect"><h2 class="sect__title mb-2">{{ $t('ppl.history') }}</h2>
          <p v-if="!p.history" class="sect__lead">{{ $t('ppl.historyOff') }} <NuxtLink class="link" to="/admin/settings/general#adminsSeeHistory">{{ $t('ppl.historyWhere') }}</NuxtLink></p>
          <p v-else-if="!p.history.length" class="sect__lead">{{ $t('ppl.historyNone') }}</p>
          <div v-else class="lines"><NuxtLink v-for="h in p.history" :key="`${h.titleId}${h.startedAt}`" class="line line--btn" :to="`/title/${h.titleId}`"><span class="line__main"><span class="line__name">{{ h.title }}{{ h.episode ? ` · ${h.episode}` : '' }}</span><span class="line__meta"><Dots :parts="[fmt.ago(h.startedAt), h.platform]" /></span></span><span class="line__meta">{{ h.completed ? $t('ppl.finished') : fmt.runtime(h.watchedMs) }}</span></NuxtLink></div></section>
      </div>

      <PersonPlugins v-else-if="tab === 'plugins'" :id="id" :name="p.name" />

      <div v-else-if="tab === 'devices'">
        <p v-if="!p.sessions.length" class="sect__lead">{{ $t('ppl.noDevices') }}</p>
        <div v-else class="lines"><div v-for="s in p.sessions" :key="s.id" class="line"><Ic class="line__ic" :n="deviceIcon(s.platform)" /><span class="line__main"><span class="line__name">{{ s.name }}</span><span class="line__meta"><Dots :parts="[s.current && $t('settings.thisDevice'), $t('ppl.seen', { ago: fmt.ago(s.lastSeenAt) }), $t('ppl.since', { date: fmt.date(s.createdAt) })]" /></span></span><button v-if="!s.current" type="button" class="btn btn--text" :disabled="busy" @click="signOut(s)">{{ $t('settings.signOut') }}</button></div></div>
        <button v-if="p.sessions.length > 1" type="button" class="btn btn--ghost btn--sm mt-5" @click="outAll = true">{{ $t('ppl.outAll') }}</button>
      </div>

      <div v-else>
        <div class="eyes__head"><p class="sect__lead mb-0!">{{ $t('ppl.eyesNote', { name: p.name }) }}</p><input v-model="q" class="input input--sm" type="search" :placeholder="$t('ppl.eyesFind')" :aria-label="$t('ppl.eyesFind')"></div>
        <ErrorBlock v-if="seenError" :error="seenError" @retry="reSee" />
        <p v-else-if="seen && !seen.length" class="sect__lead" role="status">{{ $t('ppl.eyesNone') }}</p>
        <div v-else class="eyes"><NuxtLink v-for="c in seen ?? []" :key="c.id" class="eyes__one" :to="`/title/${c.id}`"><span class="eyes__img"><Art :src="c.poster" :w="140" title="" /></span><span class="eyes__name">{{ c.title }}</span><span class="line__meta"><Dots :parts="[c.year, c.ageRating]" /></span></NuxtLink></div>
      </div>

      <Confirm v-model:open="making" :title="$t('ppl.makeQ', { name: p.name })" :text="$t('ppl.makeText')" :action="$t('ppl.make')" :busy="busy" @confirm="makeAdmin" />
      <PasswordLink :id="id" v-model:open="relink" :name="p.name" />
      <Confirm v-model:open="closing" :title="$t('ppl.blockOneQ', { name: p.name })" :text="$t('ppl.blockText')" :action="$t('ppl.block')" :busy="busy" @confirm="block(p, true).then(() => closing = false)" />
      <Confirm v-model:open="removing" :title="$t('admin.userRemoveQ', { name: p.name })" :text="$t('admin.userRemoveText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
      <Confirm v-model:open="outAll" :title="$t('ppl.outAllQ', { name: p.name })" :text="$t(self ? 'ppl.outAllSelf' : 'ppl.outAllText')" :action="$t('ppl.outAll')" :busy="busy" @confirm="signOutAll" />
    </template>
  </div>
</template>
