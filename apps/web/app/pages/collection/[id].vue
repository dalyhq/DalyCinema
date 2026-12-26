<script setup lang="ts">
import type { CollectionDetail } from '~/api/types'
import { api } from '~/api/client'
const id = useRoute().params.id as string
const { t } = useI18n()
const ui = useUi()
const auth = useAuth()
const { data, error, reload } = useLoad(() => api.get<CollectionDetail>(`/collections/${id}`))
const { busy, act } = useAct()
useHead({ title: () => data.value?.title ?? '' })
const canEdit = computed(() => !!data.value && (data.value.mine || (data.value.shared && auth.isAdmin)))

// ─── Порядок: сохраняется сразу, как отпустили строку ───
const ordering = ref(false)
/** Правки уходят по одной: быстрые перестановки не должны обогнать друг друга */
let last: Promise<unknown> = Promise.resolve()
const order = computed({
  get: () => data.value?.items.map(i => i.id) ?? [],
  set: (ids) => {
    const c = data.value!
    const gone = c.items.filter(i => !ids.includes(i.id))
    data.value = { ...c, count: c.count - gone.length, items: ids.map(x => c.items.find(i => i.id === x)!) }
    last = last.then(async () => {
      const ok = await act(async () => {
        for (const g of gone) await api.del(`/collections/${id}/titles/${g.id}`)
        if (!gone.length) await api.patch(`/collections/${id}`, { order: ids })
      })
      if (!ok) reload()
    })
  },
})
const options = computed(() => data.value?.items.map(i => ({ value: i.id, label: i.title, image: i.poster ?? null })) ?? [])

const editing = ref(false)
const removing = ref(false)
const queue = useQueue()
const menu = (el: Element) => ui.openMenu(data.value!.title, [
  { icon: 'ph:play', label: t('coll.play'), act: () => queue.start({ collectionId: id }, data.value!.title) },
  { icon: 'ph:shuffle', label: t('que.mix'), act: () => queue.start({ collectionId: id, shuffle: true }, data.value!.title) },
  ...(canEdit.value ? [
  { icon: 'ph:pencil-simple', label: t('act.edit'), act: () => { editing.value = true } },
  { icon: 'ph:trash', label: t('coll.remove'), danger: true, act: () => { removing.value = true } },
  ] : []),
], el)
const remove = async () => { if (await act(() => api.del(`/collections/${id}`), t('coll.removed'))) navigateTo('/list?tab=collections', { replace: true }) }
</script>

<template>
  <div class="page--plain">
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <template v-else>
      <NuxtLink class="btn btn--text -ml-3" to="/list?tab=collections"><Ic n="ph:caret-left" />{{ $t('coll.tab.collections') }}</NuxtLink>
      <div class="page__head"><div class="min-w-0"><h1 class="page__title">{{ data?.title ?? '…' }}</h1><p v-if="data" class="coll__meta mt-1"><Dots :parts="[$t('n.titles', data.count), $t(data.shared ? 'coll.sharedLong' : 'coll.own')]" /></p></div>
        <div v-if="data" class="page__end"><button v-if="canEdit && data!.items.length > 1 || ordering" type="button" class="btn btn--ghost btn--sm" @click="ordering = !ordering"><Ic :n="ordering ? 'ph:check' : 'ph:arrows-down-up'" /><span>{{ $t(ordering ? 'coll.done' : 'coll.order') }}</span></button><button type="button" class="icon-btn" :aria-label="$t('act.moreTitle', { title: data!.title })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></div></div>
      <div v-if="!data" class="grid-posters"><div v-for="n in 12" :key="n" class="sk aspect-[2/3]" /></div>
      <StateBlock v-else-if="!data.items.length" :title="$t('coll.none')" :text="$t('coll.noneText')"><NuxtLink class="btn btn--ghost" to="/movies">{{ $t('nav.catalog') }}</NuxtLink></StateBlock>
      <div v-else-if="ordering" class="max-w-2xl"><OrderList v-model="order" :label="$t('coll.order')" :options="options" /></div>
      <div v-else class="grid-posters"><TitleTile v-for="i in data.items" :key="i.id" :t="i" /></div>
      <CollectionForm v-model:open="editing" :collection="data" @saved="reload" />
      <Confirm v-model:open="removing" :title="$t('coll.removeQ', { title: data?.title })" :text="$t('coll.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
    </template>
  </div>
</template>
