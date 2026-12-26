<script setup lang="ts">
import type { ContinueItem } from '~/api/types'
const props = defineProps<{ item: ContinueItem }>()
const emit = defineEmits<{ hide: [how: 'watched' | 'hidden'] }>()
const ui = useUi()
const fmt = useFmt()
const { t } = useI18n()
const target = computed(() => props.item.target)
const progress = computed(() => (target.value.durationMs ? target.value.positionMs / target.value.durationMs : 0))
const sub = computed(() => [
  target.value.episode != null ? fmt.seasonEp(target.value.season, target.value.episode) : null,
  target.value.state === 'next' ? t('title.nextEp') : fmt.left(target.value),
])
function menu(el: Element) {
  ui.openMenu(props.item.title.title, [
    { icon: 'ph:play', label: t('act.resume'), act: () => navigateTo(watchLink(target.value)) },
    ...(target.value.recall ? [{ icon: 'ph:clock-counter-clockwise', label: t('recall.act'), act: () => { ui.recalling = { titleId: props.item.title.id, title: props.item.title.title } } }] : []),
    { icon: 'ph:info', label: t('act.info'), act: () => navigateTo(`/title/${props.item.title.id}`) },
    { icon: 'ph:check-circle', label: t(target.value.episodeId ? 'act.watchedEp' : 'act.watched'), act: () => emit('hide', 'watched') },
    { icon: 'ph:x-circle', label: t('act.hideContinue'), act: () => emit('hide', 'hidden') },
  ], el)
}
const card = useTemplateRef<HTMLElement>('card')
const act = () => menu(card.value!.querySelector('.card__media')!)
const press = usePress(act, () => { ui.glance = { x: props.item.title, target: target.value, menu: act } })
const { open, close, on: hover } = useGlance(card)
const hands = both(press.on, hover)
// Следующую серию без спойлеров показывает кадр самого тайтла
const auth = useAuth()
const secret = computed(() => auth.prefs.noSpoilers && !!target.value.episodeId && !(target.value.positionMs > 0))
const art = computed(() => (secret.value ? props.item.title.backdrop : null) ?? props.item.still ?? props.item.title.backdrop ?? props.item.title.poster)
</script>

<template>
  <div ref="card" class="card card--still card--continue" v-on="hands" @click.capture="press.clickCapture">
    <NuxtLink class="card__link" :to="watchLink(target)" draggable="false" :aria-label="$t('act.resumeTitle', { title: item.title.title })">
      <span class="card__media" :class="{ spoil: secret && !item.title.backdrop }">
        <Art :src="art" :w="380" :title="item.title.title" />
        <span class="card__play"><Ic n="ph:play-fill" /></span>
        <ProgressLine v-if="progress > 0" class="progress--card" :value="progress" />
      </span>
      <span class="card__title">{{ item.title.title }}</span>
      <span class="card__sub"><Dots :parts="sub" /></span>
    </NuxtLink>
    <Transition name="glance"><GlanceCard v-if="open" :x="item.title" :target="target" @close="close" @menu="close(); act()" /></Transition>
    <button class="more-btn" type="button" :aria-label="$t('act.moreTitle', { title: item.title.title })" aria-haspopup="menu" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
  </div>
</template>
