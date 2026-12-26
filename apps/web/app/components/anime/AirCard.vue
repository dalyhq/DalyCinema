<script setup lang="ts">
import type { Airing } from '~/api/types'
// Серия на полке «Сегодня выходят»
const props = defineProps<{ a: Airing }>()
const ui = useUi()
const { link, menu } = useDiscover()
const { time, relative } = useAiring()
const card = useTemplateRef<HTMLElement>('card')
const act = () => menu(props.a.item, card.value?.querySelector('.card__media'))
const press = usePress(act, () => { ui.glance = { x: props.a.item, menu: act } })
const { open, close, on: hover } = useGlance(card)
const hands = both(press.on, hover)
</script>

<template>
  <div ref="card" class="card card--poster" v-on="hands" @click.capture="press.clickCapture">
    <NuxtLink class="card__link" :to="link(a.item)" draggable="false" @click="ui.peek = a.item">
      <span class="card__media"><Art :src="a.item.posterUrl" :w="200" :title="a.item.title" /><span v-if="a.here" class="card__here" role="img" :aria-label="$t('explore.here')" :title="$t('explore.here')"><Ic n="ph:play-circle-fill" /></span></span>
      <span class="card__title">{{ a.item.title }}</span>
      <span class="card__sub" :title="relative(a.airsAt)"><Ic v-if="a.mine" n="ph:bookmark-simple-fill" class="air__mine" role="img" :aria-label="$t('anime.mineMark')" /><Dots :parts="[time(a.airsAt), $t('n.nth', { n: a.episode })]" /></span>
    </NuxtLink>
    <Transition name="glance"><GlanceCard v-if="open" :x="a.item" @close="close" @menu="close(); act()" /></Transition>
  </div>
</template>
