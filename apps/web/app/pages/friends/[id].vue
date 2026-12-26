<script setup lang="ts">
import type { FriendPage } from '~/api/types'
import { api } from '~/api/client'
const id = useRoute().params.id as string
const { t } = useI18n()
const { data, error, reload } = useLoad(s => api.get<FriendPage>(`/friends/${id}`, undefined, s))
useHead({ title: () => data.value?.friend.name ?? t('friends.title') })
const state = useFriendState()
const f = computed(() => data.value?.friend)
const ui = useUi()
const safety = useSafety()
watch(() => safety.hidden.has(id), (gone) => { if (gone) navigateTo('/friends', { replace: true }) })
</script>

<template>
  <div class="page--plain">
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data || !f" class="flex items-center gap-5" aria-busy="true"><span class="sk size-20 rounded-full!" /><span class="sk h-9 w-56" /></div>
    <template v-else>
      <div class="friendhead"><FriendFace class="friendhead__face" :name="f.name" :src="f.avatarUrl" :online="f.online" /><div class="min-w-0"><h1 class="page__title">{{ f.name }}</h1><p v-if="state(f)" class="friendhead__state">{{ state(f) }}</p></div>
        <NuxtLink v-if="f.watching?.roomId" class="btn btn--play" :to="{ path: `/watch/${f.watching.title.id}`, query: { room: f.watching.roomId } }"><Ic n="ph:users-three" /><span>{{ $t('friends.join') }}</span></NuxtLink><NuxtLink v-else-if="f.watching" class="btn btn--ghost" :to="`/title/${f.watching.title.id}`"><span>{{ $t('friends.what') }}</span></NuxtLink><button v-if="safety.about(f)" type="button" class="icon-btn friendhead__more" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: f.name })" @click="ui.openMenu(f.name, safety.items(f), $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div>
      <StateBlock v-if="!data.recent.length && !data.loved.length" :title="$t(data.open ? 'friends.nothing' : 'friends.closed')" />
      <section v-if="data.loved.length" class="sect"><h2 class="sect__title mb-3">{{ $t('friends.loved') }}</h2><div class="grid-posters"><TitleTile v-for="x in data.loved" :key="x.id" :t="x" /></div></section>
      <section v-if="data.recent.length" class="sect"><h2 class="sect__title mb-3">{{ $t('friends.recent') }}</h2><div class="grid-posters"><TitleTile v-for="x in data.recent" :key="x.id" :t="x" /></div></section>
    </template>
  </div>
</template>
