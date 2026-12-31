<script setup lang="ts">
import type { Friend, FriendBrief } from '~/api/types'
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
useHead({ title: t('friends.title') })
const { data, error, reload } = useLoad(loadFriends)
// Кто что смотрит, меняется само
useIntervalFn(() => { if (!document.hidden) reload() }, 30_000)
const { busy, add, remove } = useFriends(reload)
const state = useFriendState()
const safety = useSafety()
// Блокировка кончает и дружбу
watch(() => safety.turn, reload)
const adding = ref(false)
const { bind } = useSettings()
const visible = bind('friendsSee')
const hidden = bind('privateSession')
/** Сначала те, кто смотрит, потом кто в сети */
const sorted = computed(() => [...data.value?.friends ?? []].sort((a, b) => Number(!!b.watching) - Number(!!a.watching) || Number(b.online) - Number(a.online)))
const nobody = computed(() => !!data.value && !data.value.friends.length && !data.value.away.length && !data.value.incoming.length && !data.value.outgoing.length)
const parting = shallowRef<FriendBrief | null>(null)
const partOpen = computed({ get: () => !!parting.value, set: (o) => { if (!o) parting.value = null } })
async function part() { if (await remove(parting.value!, t('friends.removed'))) parting.value = null }
const join = (f: Friend) => navigateTo({ path: `/watch/${f.watching!.title.id}`, query: { room: f.watching!.roomId } })
const menu = (f: Friend, el: Element) => ui.openMenu(f.name, [
  ...(f.watching ? [{ icon: 'ph:film-slate', label: f.watching.title.title, act: () => navigateTo(`/title/${f.watching!.title.id}`) }] : []),
  { icon: 'ph:user', label: t('friends.open'), act: () => navigateTo(`/friends/${f.id}`) },
  { icon: 'ph:user-minus', label: t('friends.remove'), act: () => { parting.value = f } },
  ...safety.items(f),
], el)
</script>

<template>
  <div class="page--plain page--narrow">
    <div class="page__head"><h1 class="page__title">{{ $t('friends.title') }}</h1><button type="button" class="btn btn--ghost" @click="adding = true"><Ic n="ph:user-plus" /><span>{{ $t('friends.add') }}</span></button></div>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data" class="lines" aria-busy="true"><div v-for="n in 4" :key="n" class="line"><span class="sk size-11 rounded-full!" /><span class="line__main gap-2!"><span class="sk h-4 w-2/5" /><span class="sk h-3 w-1/4" /></span></div></div>
    <template v-else>
      <p v-if="data.shared === 'login'" class="friends__note">{{ $t('friends.login', { name: data.provider }) }} <a class="link" href="/api/auth/oidc/login?next=/friends">{{ $t('friends.loginDo') }}</a></p>
      <p v-else-if="data.shared === 'down'" class="friends__note" role="status">{{ $t('friends.down', { name: data.provider }) }}</p>

      <section v-if="data.incoming.length" class="sect"><h2 class="sect__title mb-3">{{ $t('friends.incoming') }}</h2><ul class="lines"><li v-for="p in data.incoming" :key="p.id" class="line line--friend"><FriendFace :name="p.name" :src="p.avatarUrl" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta">{{ fmt.ago(p.since) }}</span></span><span class="line__end"><button type="button" class="btn btn--play btn--sm" :disabled="busy" @click="add(p)">{{ $t('friends.accept') }}</button><button type="button" class="btn btn--text" :disabled="busy" @click="remove(p)">{{ $t('friends.decline') }}</button><button v-if="safety.about(p)" type="button" class="icon-btn" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: p.name })" @click="ui.openMenu(p.name, safety.items(p), $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></span></li></ul></section>

      <StateBlock v-if="nobody" :title="$t('friends.empty')" :text="$t('friends.emptyText')"><button type="button" class="btn btn--play" @click="adding = true"><Ic n="ph:user-plus" /><span>{{ $t('friends.add') }}</span></button></StateBlock>
      <ul v-if="sorted.length" class="lines sect"><li v-for="f in sorted" :key="f.id" class="line line--friend">
        <NuxtLink class="friend" :to="`/friends/${f.id}`"><FriendFace :name="f.name" :src="f.avatarUrl" :online="f.online" /><span class="line__main"><span class="line__name">{{ f.name }}</span><span v-if="state(f)" class="line__meta" :class="{ 'text-fg-2!': f.watching }">{{ state(f) }}</span></span></NuxtLink>
        <span class="line__end"><button v-if="f.watching?.roomId" type="button" class="btn btn--ghost btn--sm" @click="join(f)"><Ic n="ph:users-three" /><span>{{ $t('friends.join') }}</span></button><button type="button" class="icon-btn" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: f.name })" @click="menu(f, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></span>
      </li></ul>

      <section v-if="data.away.length" class="sect"><h2 class="sect__title">{{ $t('friends.away') }}</h2><p class="sect__lead">{{ $t('friends.awayNote', { name: data.provider }) }}</p><ul class="lines"><li v-for="p in data.away" :key="p.id" class="line"><FriendFace :name="p.name" :src="p.avatarUrl" /><span class="line__main"><span class="line__name">{{ p.name }}</span></span><button type="button" class="btn btn--text" @click="parting = p">{{ $t('friends.remove') }}</button></li></ul></section>
      <section v-if="data.outgoing.length" class="sect"><h2 class="sect__title mb-3">{{ $t('friends.outgoing') }}</h2><ul class="lines"><li v-for="p in data.outgoing" :key="p.id" class="line"><FriendFace :name="p.name" :src="p.avatarUrl" /><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta">{{ fmt.ago(p.since) }}</span></span><button type="button" class="btn btn--text" :disabled="busy" @click="remove(p)">{{ $t('friends.cancel') }}</button></li></ul></section>

      <section class="sect"><SetRow id="friends" :name="$t('friends.visible')" :note="$t('friends.visibleNote')"><Toggle :model-value="visible !== false" :label="$t('friends.visible')" @update:model-value="visible = $event" /></SetRow>
        <SetRow id="private" :name="$t('friends.private')" :note="$t(hidden ? 'friends.privateOn' : 'friends.privateNote')"><Toggle :model-value="!!hidden" :label="$t('friends.private')" @update:model-value="hidden = $event" /></SetRow></section>
      <BlockedList />
      <AddFriend v-model:open="adding" :link="data.link" :provider="data.provider" @changed="reload" />
      <Confirm v-model:open="partOpen" :title="$t('friends.removeQ', { name: parting?.name })" :text="$t(data.shared === 'on' ? 'friends.removeShared' : 'friends.removeText')" :action="$t('friends.remove')" :busy="busy" @confirm="part" />
    </template>
  </div>
</template>
