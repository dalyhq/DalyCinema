<script setup lang="ts">
import type { AdminUser, People, PersonRow, PersonStatus, Role } from '~/api/types'
import { NuxtLink } from '#components'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const board = useAdmin()
const route = useRoute()
const status = ref<PersonStatus | ''>((['active', 'waiting', 'blocked', 'expired'] as const).find(s => s === route.query.status) ?? '')
const role = ref<Role | ''>('')
const sort = ref<'name' | 'seen' | 'watched'>('name')
const q = ref('')
const asked = refDebounced(q, 200)
const { data, error, pending, reload } = useLoad(async s => toPeople(await api.get<People | AdminUser[]>('/admin/users', { q: asked.value, status: status.value, role: role.value, sort: sort.value }, s), asked.value, status.value, role.value), [asked, status, role, sort])
watch(status, s => navigateTo({ query: s ? { status: s } : {} }, { replace: true }))
const refresh = () => { board.refresh(); return reload() }
const { data: presets } = usePresets()
const { busy, act, give, block, let: letChoose } = usePeopleActions(refresh)

const plain = computed(() => !asked.value.trim() && !status.value && !role.value)
/** Ожидающие — сверху и отдельно: им нужно решение */
const queue = computed(() => (data.value?.items ?? []).filter(p => p.status === 'waiting'))
const rest = computed(() => (data.value?.items ?? []).filter(p => p.status !== 'waiting'))
const all = computed(() => Object.values(data.value?.counts ?? {}).reduce((a, b) => a + b, 0))
const states = computed(() => [{ value: '' as const, n: all.value }, ...(['active', 'waiting', 'blocked', 'expired'] as const).map(s => ({ value: s, n: data.value?.counts[s] ?? 0 })).filter(s => s.n || s.value === status.value)])

const ways = computed(() => waysHere(auth.downloadsOn, auth.requestsOn))
const facts = (p: PersonRow) => [
  p.status === 'active' && (p.roles.includes('admin') ? t('role.admin') : ways.value.length ? t(`way.short.${wayHere(p, auth.downloadsOn, auth.requestsOn)}`) : t('role.viewer')),
  p.libraryIds && t('access.libraries', p.libraryIds.length),
  p.maxAge != null && t('access.upTo', { n: p.maxAge }),
  p.accessUntil && p.status === 'active' && t('ppl.until', { date: fmt.date(p.accessUntil) }),
]

/* Выбор нескольких */
const choosing = ref(false)
const chosen = ref(new Set<string>())
const toggle = (id: string) => { const s = new Set(chosen.value); if (!s.delete(id)) s.add(id); chosen.value = s }
function stop() { choosing.value = false; chosen.value = new Set() }
const picked = computed(() => (data.value?.items ?? []).filter(p => chosen.value.has(p.id)))
const bulk = (patch: { presetId?: string, blocked?: boolean }) => act(async () => {
  const r = await api.post<{ done: number, skipped: { id: string, reason: string }[] }>('/admin/users/bulk', { ids: [...chosen.value], patch })
  const names = (r?.skipped ?? []).map(s => `${data.value?.items.find(p => p.id === s.id)?.name ?? ''}: ${s.reason}`)
  stop()
  await refresh()
  ui.toast([t('ppl.bulkDone', { n: r?.done ?? 0 }), ...names].join('. '), { long: names.length > 0 })
})
const bulkMenu = (el: Element) => ui.openMenu(t('ppl.giveMany'), (presets.value ?? []).map(p => ({ icon: 'ph:identification-card', label: p.name, act: () => bulk({ presetId: p.id }) })), el)
const closing = ref(false)

const removing = shallowRef<PersonRow | null>(null)
const removeOpen = computed({ get: () => !!removing.value, set: (o) => { if (!o) removing.value = null } })
const remove = () => act(async () => { await api.del(`/admin/users/${removing.value!.id}`); removing.value = null; await refresh() }, t('ppl.removed'))
const menu = (p: PersonRow, el: Element) => ui.openMenu(p.name, [
  { icon: 'ph:user', label: t('ovw.person'), act: () => navigateTo(`/admin/people/${p.id}`) },
  ...(p.id === auth.me?.id ? [] : [
    ...(p.status !== 'active' || p.roles.includes('admin') || !auth.downloadsOn || !auth.requestsOn ? [] : [wayOf(p) === 'self' ? { icon: 'ph:hand-waving', label: t('way.toAsk'), act: () => letChoose(p, 'ask') } : { icon: 'ph:magnifying-glass', label: t('way.toSelf'), act: () => letChoose(p, 'self') }]),
    p.status === 'blocked' ? { icon: 'ph:lock-simple-open', label: t('ppl.unblock'), act: () => block(p, false) } : { icon: 'ph:prohibit', label: t('ppl.block'), act: () => block(p, true) },
    { icon: 'ph:trash', label: t('act.delete'), danger: true, act: () => { removing.value = p } },
  ]),
], el)
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('adm.group.people') }}</h1><div class="page__end"><button v-if="!choosing && all > 1" type="button" class="btn btn--text btn--sm" @click="choosing = true">{{ $t('ppl.choose') }}</button><NuxtLink class="btn btn--ghost btn--sm" to="/admin/people/invites?new=1"><Ic n="ph:user-plus" /><span>{{ $t('ppl.invite') }}</span></NuxtLink></div></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-if="data">
      <div v-if="all > 1" class="filters ppl__filters"><div class="seg -ml-3" role="radiogroup" :aria-label="$t('ppl.state')"><button v-for="s in states" :key="s.value" type="button" role="radio" :aria-checked="status === s.value" @click="status = s.value">{{ $t(s.value ? `ppl.states.${s.value}` : 'ppl.states.all') }} <span class="text-fg-3">{{ s.n }}</span></button></div>
        <div class="filters__end"><input v-model="q" class="input input--sm w-52!" type="search" :placeholder="$t('ppl.find')" :aria-label="$t('ppl.find')"><Pick v-model="role" :label="$t('ppl.role')" neutral="" :options="[{ value: '', label: $t('ppl.anyRole') }, ...(['viewer', 'finder', 'downloader', 'approver', 'admin'] as const).map(r => ({ value: r, label: $t(`role.${r}`) }))]" /><Pick v-model="sort" :label="$t('sort.label')" :options="(['name', 'seen', 'watched'] as const).map(s => ({ value: s, label: $t(`ppl.sort.${s}`) }))" /></div></div>

      <section v-if="queue.length" class="sect mt-0!" :aria-label="$t('ppl.states.waiting')">
        <h2 v-if="plain" class="sect__title mb-2">{{ $t('ppl.waitTitle') }}</h2>
        <div class="lines"><div v-for="p in queue" :key="p.id" class="line wait"><Check v-if="choosing" :model-value="chosen.has(p.id)" :label="p.name" @update:model-value="toggle(p.id)" /><span class="avatar"><Face :name="p.name" :src="p.avatarUrl" /></span><NuxtLink class="line__main" :to="`/admin/people/${p.id}`"><span class="line__name">{{ p.name }}</span><span class="line__meta"><Dots :parts="[p.email, $t('ppl.came', { ago: fmt.ago(p.createdAt) })]" /></span></NuxtLink>
          <span v-if="!choosing" class="chips wait__as" role="group" :aria-label="$t('ppl.admitAs', { name: p.name })"><button v-for="x in presets ?? []" :key="x.id" type="button" class="chip" :disabled="busy" @click="give(p, x)">{{ x.name }}</button></span>
          <button v-if="!choosing" type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu(p, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
        <p v-if="plain && !choosing" class="field__hint mt-3">{{ $t('ppl.waitNote') }}</p>
      </section>

      <section v-if="rest.length" class="sect" :class="{ 'mt-0!': !queue.length }">
        <h2 v-if="plain && queue.length" class="sect__title mb-2">{{ $t('ppl.inside') }}</h2>
        <div class="lines"><component :is="choosing ? 'label' : 'div'" v-for="p in rest" :key="p.id" class="line pers" :class="{ 'is-off': p.status !== 'active' }"><Check v-if="choosing" :model-value="chosen.has(p.id)" :label="p.name" @update:model-value="toggle(p.id)" /><span class="avatar"><Face :name="p.name" :src="p.avatarUrl" /></span>
          <component :is="choosing ? 'span' : NuxtLink" class="line__main pers__who" :to="choosing ? undefined : `/admin/people/${p.id}`"><span class="line__name">{{ p.name }}</span><span class="line__meta">{{ p.email || p.note }}</span></component>
          <span class="pers__facts line__meta"><span v-if="p.status !== 'active'" class="text-danger">{{ $t(`ppl.is.${p.status}`) }}</span><Dots v-else :parts="facts(p)" /></span>
          <span class="pers__seen line__meta"><template v-if="p.nowPlaying"><Ic n="ph:play-fill" />{{ p.nowPlaying }}</template><template v-else>{{ p.lastSeenAt ? fmt.ago(p.lastSeenAt) : $t('ppl.never') }}</template></span>
          <span class="pers__time line__meta" :title="$t('ppl.watched30')">{{ p.watchedMs30 ? fmt.runtime(p.watchedMs30) : '—' }}</span>
          <button v-if="!choosing" type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: p.name })" @click="menu(p, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></component></div>
      </section>
      <StateBlock v-if="!data.items.length && !pending" icon="ph:users" :title="$t('filter.nothing')"><button type="button" class="btn btn--ghost" @click="q = ''; status = ''; role = ''">{{ $t('ppl.showAll') }}</button></StateBlock>
      <StateBlock v-else-if="plain && all < 2" icon="ph:users" :title="$t('ppl.alone')" :text="$t('ppl.aloneText')"><NuxtLink class="btn btn--play" to="/admin/people/invites?new=1"><Ic n="ph:user-plus" /><span>{{ $t('ppl.invite') }}</span></NuxtLink></StateBlock>
    </template>

    <div v-if="choosing" class="bulk" role="toolbar" :aria-label="$t('ppl.chosen', { n: chosen.size })"><span class="bulk__n" role="status">{{ $t('ppl.chosen', { n: chosen.size }) }}</span><button type="button" class="btn btn--ghost btn--sm" :disabled="busy || !chosen.size" @click="bulkMenu($event.currentTarget as Element)">{{ $t('ppl.giveMany') }}</button><button v-if="!picked.length || picked.some(p => p.status !== 'blocked')" type="button" class="btn btn--ghost btn--sm" :disabled="busy || !chosen.size" @click="closing = true">{{ $t('ppl.block') }}</button><button v-else type="button" class="btn btn--ghost btn--sm" :disabled="busy" @click="bulk({ blocked: false })">{{ $t('ppl.unblock') }}</button><button type="button" class="icon-btn" :aria-label="$t('act.cancel')" @click="stop"><Ic n="ph:x" /></button></div>
    <Confirm v-model:open="closing" :title="$t('ppl.blockQ', { n: chosen.size })" :text="$t('ppl.blockText')" :action="$t('ppl.block')" :busy="busy" @confirm="bulk({ blocked: true }).then(() => closing = false)" />
    <Confirm v-model:open="removeOpen" :title="$t('admin.userRemoveQ', { name: removing?.name })" :text="$t('admin.userRemoveText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
  </div>
</template>
