<script setup lang="ts">
import type { TitleCard } from '~/api/types'
const props = defineProps<{ t: TitleCard, still?: boolean, /** ширина картинки */ w?: number, pickable?: boolean, /** полка рекомендаций и место на ней */ shelf?: string, place?: number }>()
const ui = useUi()
const fmt = useFmt()
const { isGone } = useTaste()
const card = useTemplateRef<HTMLElement>('card')
const opened = useSeen(card, () => (props.shelf ? { titleId: props.t.id, shelf: props.shelf, place: props.place ?? 0 } : null))
const { on, click, picking, chosen, menu } = useTile(() => props.t, () => props.pickable, opened)
const { open, close, on: hover } = useGlance(card, () => !picking.value)
const hands = both(on, hover)
</script>

<template>
  <GoneCard v-if="t.reason && isGone(t)" :x="t" :still="still" />
  <div v-else ref="card" class="card" :class="[still ? 'card--still' : 'card--poster', { 'is-picked': chosen, 'card--advised': t.reason }]" v-on="hands" @click.capture="click">
    <NuxtLink class="card__link" :to="`/title/${t.id}`" draggable="false" :role="picking ? 'checkbox' : undefined" :aria-checked="picking ? chosen : undefined" @click="opened()">
      <span class="card__media">
        <Art :src="still ? t.backdrop ?? t.poster : t.poster ?? t.backdrop" :w="w ?? (still ? 360 : 200)" :title="t.title" />
        <span v-if="picking" class="card__tick"><Ic n="ph:check-bold" /></span>
        <span v-else-if="ui.watched(t)" class="card__done" :title="$t('title.watched')"><Ic n="ph:check-circle-fill" /></span>
      </span>
      <span class="card__title">{{ t.title }}</span>
      <span v-if="t.reason" class="card__why">{{ t.reason }}</span>
      <span v-else class="card__sub"><Dots :parts="[!t.dub && fmt.kind(t), t.year]" /><DubMark v-if="t.dub" :dub="t.dub" /></span>
    </NuxtLink>
    <Transition name="glance"><GlanceCard v-if="open" :x="t" @close="close" @go="opened()" @menu="close(); menu(card?.querySelector('.card__media'))" /></Transition>
    <span v-if="t.reason && !picking" class="card__corner"><button class="card__more" type="button" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: t.title })" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></span>
  </div>
</template>
