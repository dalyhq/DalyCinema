<script setup lang="ts">
import type { DiscoverItem } from '~/api/types'
// Вариант на вечер: кадр, причина и главное действие сразу под рукой
const props = defineProps<{ d: DiscoverItem, place: number }>()
const ui = useUi()
const auth = useAuth()
const fmt = useFmt()
const { t } = useI18n()
const { idOf, link, inList, toggle, menu, busy } = useDiscover()
const { isGone, verdict } = useTaste()
const card = useTemplateRef<HTMLElement>('card')
const opened = useSeen(card, () => ({ ...tasteTarget(props.d, idOf(props.d)), shelf: 'pick', place: props.place }))
const press = usePress(() => menu(props.d, card.value?.querySelector('.card__media')))
const listed = computed(() => inList(props.d))
const go = () => { ui.peek = props.d; opened() }
</script>

<template>
  <GoneCard v-if="isGone(d)" :x="d" still role="listitem" />
  <article v-else ref="card" class="card pickc" role="listitem" v-on="press.on" @click.capture="press.clickCapture">
    <NuxtLink class="card__link" :to="link(d)" draggable="false" @click="go">
      <span class="card__media"><Art :src="d.backdropUrl ?? d.posterUrl" :w="480" :title="d.title" /><span v-if="verdict(d) === 'more'" class="card__here" role="img" :aria-label="$t('rec.more')"><Ic n="ph:plus-circle-fill" /></span></span>
      <span class="pickc__title">{{ d.title }}</span>
      <span class="card__sub"><Dots :parts="[fmt.kind(d), d.year, d.genres.slice(0, 2).join(', ')]" :rating="d.rating" /></span>
      <span v-if="d.reason || d.match != null" class="pickc__why"><Dots :parts="[d.match != null && t('rec.match', { n: Math.round(d.match) }), d.reason]" /></span>
      <span v-if="d.overview" class="pickc__about">{{ d.overview }}</span>
    </NuxtLink>
    <div class="pickc__acts">
      <NuxtLink v-if="d.available" class="btn btn--sm btn--play" :to="watchLink({ titleId: idOf(d)! })" :aria-label="$t('act.watchTitle', { title: d.title })" @click="opened()"><Ic n="ph:play-fill" /><span>{{ $t('act.watch') }}</span></NuxtLink>
      <NuxtLink v-else class="btn btn--sm btn--ghost" :to="link(d, auth.canFind)" :aria-label="auth.canFind ? $t('explore.findTitle', { title: d.title }) : undefined" @click="go"><Ic :n="auth.canFind ? 'ph:magnifying-glass' : 'ph:info'" /><span>{{ $t(auth.canFind ? 'title.find' : 'act.info') }}</span></NuxtLink>
      <button class="icon-btn" :class="{ 'is-on': listed }" type="button" :disabled="busy" :aria-pressed="listed" :aria-label="$t(listed ? 'act.listRemove' : 'act.listAdd')" @click="toggle(d)"><Ic :n="busy ? 'ph:circle-notch' : listed ? 'ph:check' : 'ph:plus'" :class="{ spin: busy }" /></button>
      <button class="icon-btn" type="button" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: d.title })" @click="menu(d, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
    </div>
  </article>
</template>
