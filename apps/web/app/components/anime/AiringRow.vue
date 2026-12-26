<script setup lang="ts">
import type { Airing } from '~/api/types'
// Серия в расписании: постер, время, название в две-три строки. plain — вокруг и так только своё
const props = defineProps<{ a: Airing, plain?: boolean }>()
const ui = useUi()
const { t } = useI18n()
const { link } = useDiscover()
const { time, aired, relative } = useAiring()
const out = computed(() => aired(props.a.airsAt))
const kind = computed(() => (props.a.format && props.a.format !== 'TV' ? t(`anime.format.${props.a.format}`) : ''))
</script>

<template>
  <NuxtLink class="air" :class="{ 'is-out': out }" :to="link(a.item)" @click="ui.peek = a.item">
    <span class="air__img"><Art :src="a.item.posterUrl" :w="120" title="" /></span>
    <span class="air__text">
      <span class="air__time"><time :datetime="a.airsAt">{{ time(a.airsAt) }}</time><span>{{ relative(a.airsAt) }}</span></span>
      <span class="air__title">{{ a.item.title }}</span>
      <span class="air__sub"><Dots :parts="[$t('n.nth', { n: a.episode }), kind]" /></span>
      <span v-if="a.here || (a.mine && !plain)" class="air__marks"><span v-if="a.here" class="is-here"><Ic n="ph:play-circle-fill" />{{ $t('explore.here') }}</span><span v-if="a.mine && !plain"><Ic n="ph:bookmark-simple-fill" />{{ $t('anime.mineMark') }}</span></span>
    </span>
  </NuxtLink>
</template>
