<script setup lang="ts">
import type { PlaylistDetail, PlaylistItem } from '~/api/types'
import { api } from '~/api/client'
const id = useRoute().params.id as string
const { t } = useI18n()
const ui = useUi()
const fmt = useFmt()
const queue = useQueue()
const { data, error, reload } = useLoad(() => api.get<PlaylistDetail>(`/playlists/${id}`))
const { busy, act } = useAct()
useHead({ title: () => data.value?.title ?? '' })
const canEdit = computed(() => !!data.value && (data.value.canEdit ?? data.value.mine))

/** Правки уходят по одной: быстрые перестановки не должны обогнать друг друга */
let last: Promise<unknown> = Promise.resolve()
const keys = computed({
  get: () => data.value?.items.map(i => i.key) ?? [],
  set: (next) => {
    const p = data.value!
    const gone = p.items.filter(i => !next.includes(i.key))
    const items = next.map(k => p.items.find(i => i.key === k)!).filter(Boolean)
    data.value = { ...p, items, count: items.length, durationMs: items.reduce((n, i) => n + (i.durationMs ?? 0), 0) }
    last = last.then(async () => {
      const ok = await act(async () => {
        for (const g of gone) await api.del(`/playlists/${id}/items/${encodeURIComponent(g.key)}`)
        if (!gone.length) await api.put(`/playlists/${id}/order`, next)
      })
      if (!ok) reload()
    })
  },
})
/** Продолжаем с первого недосмотренного */
const first = computed(() => data.value?.items.find(i => i.available && !i.watched) ?? data.value?.items.find(i => i.available))
const play = (at?: PlaylistItem, shuffle = false) => queue.start({ playlistId: id, shuffle }, data.value!.title, at)
const pick = (key: string) => play(data.value!.items.find(i => i.key === key))

const editing = ref(false)
const removing = ref(false)
const menu = (el: Element) => ui.openMenu(data.value!.title, [
  ...(queue.items.length ? [{ icon: 'ph:queue', label: t('que.put'), act: () => queue.add({ playlistId: id }, data.value!.title) }] : []),
  ...(canEdit.value ? [{ icon: 'ph:pencil-simple', label: t('act.edit'), act: () => { editing.value = true } }] : []),
  ...(data.value!.mine ? [{ icon: 'ph:trash', label: t('pl.remove'), danger: true, act: () => { removing.value = true } }] : []),
], el)
const remove = async () => { if (await act(() => api.del(`/playlists/${id}`), t('pl.removed'))) navigateTo('/list?tab=playlists', { replace: true }) }
</script>

<template>
  <div class="page--plain">
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-else>
      <NuxtLink class="btn btn--text -ml-3" to="/list?tab=playlists"><Ic n="ph:caret-left" />{{ $t('pl.title') }}</NuxtLink>
      <div class="plhead"><div class="min-w-0"><h1 class="page__title">{{ data?.title ?? '…' }}</h1><p v-if="data?.description" class="plhead__text">{{ data.description }}</p><p v-if="data" class="coll__meta mt-1"><Dots :parts="[$t('pl.count', { n: data.count }), data.durationMs && fmt.runtime(data.durationMs), $t(data.shared ? 'pl.sharedLong' : 'pl.own'), data.editors.length && $t('pl.by', { names: data.editors.map(e => e.name).join(', ') })]" /></p></div></div>
      <div v-if="data" class="actions mb-6!">
        <button v-if="first" type="button" class="btn btn--play" :disabled="queue.busy" @click="play(first)"><Ic n="ph:play-fill" /><span>{{ $t(first.positionMs || first !== data.items.find(i => i.available) ? 'act.resume' : 'act.watch') }}</span></button>
        <button v-if="data.items.length > 1" type="button" class="btn btn--ghost" :disabled="queue.busy" @click="play(undefined, true)"><Ic n="ph:shuffle" /><span>{{ $t('que.mix') }}</span></button>
        <button v-if="canEdit || queue.items.length" type="button" class="round-btn" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: data.title })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
      </div>
      <div v-if="!data" class="grid max-w-4xl gap-3"><div v-for="n in 6" :key="n" class="sk h-18" /></div>
      <StateBlock v-else-if="!data.items.length" :title="$t('coll.none')" :text="$t('pl.noneText')"><NuxtLink class="btn btn--ghost" to="/movies">{{ $t('nav.catalog') }}</NuxtLink></StateBlock>
      <div v-else class="max-w-4xl"><PlayList v-model="keys" :items="data.items" :fixed="!canEdit" @pick="pick" /></div>
      <PlaylistForm v-model:open="editing" :playlist="data" @saved="reload" />
      <Confirm v-model:open="removing" :title="$t('coll.removeQ', { title: data?.title })" :text="$t('pl.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
    </template>
  </div>
</template>
