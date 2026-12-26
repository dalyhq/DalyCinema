<script setup lang="ts">
import type { DiscoverItem } from '~/api/types'
// Тайтл из всего кино: есть на сервере — ведёт себя как библиотечный, нет — заводится по нажатию
const props = defineProps<{ d: DiscoverItem, still?: boolean, /** полка и место на ней: показы и открытия записываем только у рекомендаций */ shelf?: string, place?: number }>()
const ui = useUi()
const fmt = useFmt()
const { t } = useI18n()
const { idOf, link, remind, reminding, menu, busy } = useDiscover()
const { when } = useWait()
const { isGone, verdict } = useTaste()
const card = useTemplateRef<HTMLElement>('card')
const opened = useSeen(card, () => (props.shelf ? { ...tasteTarget(props.d, idOf(props.d)), shelf: props.shelf, place: props.place ?? 0 } : null))
const act = () => menu(props.d, card.value?.querySelector('.card__media'))
const press = usePress(act, () => { ui.glance = { x: props.d, menu: act, opened } })
const { open, close, on: hover } = useGlance(card)
const hands = both(press.on, hover)
const advised = computed(() => !!props.d.reason || props.d.match != null)
const match = computed(() => (props.d.match == null ? null : t('rec.match', { n: Math.round(props.d.match) })))
</script>

<template>
  <GoneCard v-if="isGone(d)" :x="d" :still="still" />
  <div v-else ref="card" class="card" :class="[still ? 'card--still' : 'card--poster', { 'card--advised': advised }]" v-on="hands" @click.capture="press.clickCapture">
    <NuxtLink class="card__link" :to="link(d)" draggable="false" @click="ui.peek = d; opened()">
      <span class="card__media">
        <Art :src="still ? d.backdropUrl ?? d.posterUrl : d.posterUrl ?? d.backdropUrl" :w="still ? 360 : 200" :title="d.title" />
        <span v-if="verdict(d) === 'more'" class="card__here" role="img" :aria-label="$t('rec.more')" :title="$t('rec.more')"><Ic n="ph:plus-circle-fill" /></span>
        <span v-else-if="d.available" class="card__here" role="img" :aria-label="$t('explore.here')" :title="$t('explore.here')"><Ic n="ph:play-circle-fill" /></span>
      </span>
      <span class="card__title">{{ d.title }}</span>
      <span v-if="d.reason" class="card__why">{{ d.reason }}</span>
      <span v-else class="card__sub"><Dots :parts="d.premiere ? [when(d.premiere)] : [match, d.myScore && $t('anime.myScore', { n: d.myScore }), !d.dub && !match && fmt.kind(d), d.year]" /><DubMark v-if="d.dub" :dub="d.dub" /></span>
    </NuxtLink>
    <Transition name="glance"><GlanceCard v-if="open" :x="d" @close="close" @go="opened()" @menu="close(); act()" /></Transition>
    <span v-if="advised" class="card__corner"><button class="card__more" type="button" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: d.title })" @click="menu(d, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button></span>
    <span v-if="d.premiere" class="card__corner"><button class="card__bell" :class="{ 'is-on': reminding(d) }" type="button" :disabled="busy" :aria-pressed="reminding(d)" :aria-label="$t('film.remindTitle', { title: d.title })" :title="$t(reminding(d) ? 'film.reminding' : 'film.remind')" @click="remind(d)"><Ic :n="reminding(d) ? 'ph:bell-ringing-fill' : 'ph:bell'" /></button></span>
  </div>
</template>
