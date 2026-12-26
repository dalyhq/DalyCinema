<script setup lang="ts">
import type { MissingItem } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const { data, error, reload } = useLoad(() => api.get<MissingItem[]>('/missing'))
const { busy, search } = useFollow()
const looking = ref('')
async function now(m: MissingItem) { looking.value = m.title.id; if (await search(m.title.id)) await reload(); looking.value = '' }
const cur = shallowRef<MissingItem | null>(null)
const open = ref(false)
const seasonsOf = (m: MissingItem) => [...new Set(m.episodes.map(e => e.season))].map(n => ({ id: String(n), number: n, episodeCount: 0, watchedCount: 0 }))
const what = (m: MissingItem) => (m.episodes.length ? bySeason(m.episodes).map(s => t('missing.part', { season: s.season, list: s.list })).join('; ') : t('follow.noFilm'))
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.missing') }}</h1></div>
    <p class="sect__lead">{{ $t('missing.note') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !data.length" icon="ph:check-circle" :title="$t('missing.empty')" :text="$t('missing.emptyText')" />
    <div v-else class="lines"><div v-for="m in data ?? []" :key="m.title.id" class="line line--req">
      <NuxtLink class="req" :to="`/title/${m.title.id}`"><span class="req__img"><Art :src="m.title.poster ?? m.title.backdrop" :w="120" title="" /></span><span class="line__main"><span class="line__name">{{ m.title.title }}</span><span class="line__meta">{{ what(m) }}</span><span class="line__meta" :title="m.follow?.lastResult ?? undefined">{{ m.follow ? m.follow.lastResult || $t('follow.now') : $t('missing.alone') }}</span></span></NuxtLink>
      <span class="line__end"><button v-if="m.follow" type="button" class="btn btn--text" :disabled="busy" @click="now(m)"><Ic :n="looking === m.title.id ? 'ph:circle-notch' : 'ph:magnifying-glass'" :class="{ spin: looking === m.title.id }" />{{ $t('follow.search') }}</button><button v-else type="button" class="btn btn--text" @click="cur = m; open = true"><Ic n="ph:binoculars" />{{ $t('follow.act') }}</button></span>
    </div></div>
    <FollowDialog v-if="cur" v-model:open="open" :title="cur.title" :seasons="seasonsOf(cur)" @saved="reload" />
  </div>
</template>
