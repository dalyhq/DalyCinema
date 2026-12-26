<script setup lang="ts">
import type { Explore, Home } from '~/api/types'
import { api } from '~/api/client'
// Главная: порядок полок, что спрятать, свои полки медиатек
const { t } = useI18n()
const { s, save } = useSettings()
const mine = useOwnShelves()
const { data, error, reload } = useLoad(async () => {
  const [home, explore] = await Promise.all([api.get<Home>('/home', { section: 'all', all: true }), api.get<Explore>('/explore', { section: 'all' }).catch(() => null), mine.ready()])
  return mixShelves(explore, home, mine.list.filter(x => x.home).map(shelf => ({ shelf, items: [], more: false }))).map(x => ({ id: x.id, name: x.kind === 'brands' ? t('explore.brands') : x.kind === 'sagas' ? t('film.sagas') : x.title, icon: shelfIcon(x) }))
}, [() => mine.stamp])
const { data: libraries } = useLoad(() => api.get<{ id: string, name: string }[]>('/libraries').catch(() => []))
const own = computed(() => s.value.home)
const rows = computed(() => orderRows(data.value ?? [], own.value.sections))
const isHidden = (id: string) => own.value.sections.some(x => x.id === id && x.hidden)
/** Полки, которых сейчас нет, помним: завтра «Потому что…» вернётся на своё место */
const put = (ids: string[], hidden: (id: string) => boolean = isHidden) => {
  const gone = own.value.sections.filter(x => !ids.includes(x.id))
  return save({ home: { sections: [...ids.map(id => ({ id, hidden: hidden(id) })), ...gone] } })
}
const model = computed({ get: () => rows.value.map(x => x.id), set: (v) => { put(v) } })
const name = (id: string) => data.value?.find(x => x.id === id)?.name ?? id
const iconOf = (id: string) => data.value?.find(x => x.id === id)?.icon
const { list, said, dragged, grip } = useReorder(model, name)
const flip = (id: string) => put(list.value, x => (x === id ? !isHidden(x) : isHidden(x)))
const hideWatched = computed({ get: () => own.value.hideWatched, set: (v) => { save({ home: { hideWatched: v } }) } })
async function library(id: string, on: boolean) {
  await save({ home: { rows: on ? [...own.value.rows, id] : own.value.rows.filter(x => x !== id) } })
  reload()
}
</script>

<template>
  <section id="set-shelves" class="sect"><div class="flex flex-wrap items-baseline justify-between gap-x-4"><h2 class="sect__title">{{ $t('settings.shelves') }}</h2><button v-if="own.sections.length" type="button" class="btn btn--text" @click="save({ home: { ...own, sections: [] } })">{{ $t('settings.shelvesReset') }}</button></div><p class="sect__lead">{{ $t('settings.shelvesNote') }}</p>
    <ErrorBlock v-if="error && !data" :error="error" @retry="reload" />
    <div v-else-if="!data" class="grid gap-2"><div v-for="n in 6" :key="n" class="sk h-12" /></div>
    <template v-else>
      <ol class="lines order"><li v-for="id in list" :key="id" class="line order__row" :class="{ 'is-dragged': dragged(id), 'is-away': isHidden(id) }" :style="dragged(id) || undefined">
        <button type="button" class="icon-btn icon-btn--sm order__grip" :aria-label="$t('order.move', { name: name(id) })" v-on="grip(id)"><Ic n="ph:dots-six-vertical" /></button><PluginIcon v-if="iconOf(id) !== undefined" :icon="iconOf(id)!" ability="shelves" :size="20" /><span class="line__main"><span class="line__name">{{ name(id) }}</span></span>
        <button type="button" class="icon-btn icon-btn--sm" :aria-pressed="!isHidden(id)" :aria-label="$t(isHidden(id) ? 'settings.shelfShow' : 'settings.shelfHide', { name: name(id) })" :title="$t(isHidden(id) ? 'settings.shelfShow' : 'settings.shelfHide', { name: name(id) })" @click="flip(id)"><Ic :n="isHidden(id) ? 'ph:eye-slash' : 'ph:eye'" /></button>
      </li></ol>
      <p class="sr-only" aria-live="polite">{{ said }}</p>
    </template>
  </section>
  <SetOwn v-if="data || error" />
  <section class="sect"><h2 class="sect__title">{{ $t('settings.onHome') }}</h2>
    <SetRow id="hideWatched" :name="$t('settings.hideWatched')" :note="$t('settings.hideWatchedNote')"><Toggle v-model="hideWatched" :label="$t('settings.hideWatched')" /></SetRow></section>
  <section v-if="libraries?.length" id="set-rows" class="sect"><h2 class="sect__title">{{ $t('settings.libraryRows') }}</h2><p class="sect__lead">{{ $t('settings.libraryRowsNote') }}</p>
    <SetRow v-for="l in libraries" :id="`lib-${l.id}`" :key="l.id" :name="l.name"><Toggle :model-value="own.rows.includes(l.id)" :label="l.name" @update:model-value="library(l.id, $event)" /></SetRow></section>
</template>
