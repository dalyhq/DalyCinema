<script setup lang="ts">
import type { TitleCard } from '~/api/types'
// Каталог списком: больше сведений в строке, меню «⋯» видно всегда
const props = defineProps<{ t: TitleCard, pickable?: boolean }>()
const ui = useUi()
const fmt = useFmt()
const { t: tr } = useI18n()
const { on, click, picking, chosen, menu } = useTile(() => props.t, () => props.pickable)
const watched = computed(() => ui.watched(props.t))
</script>

<template>
  <div class="tline" :class="{ 'is-picked': chosen }" v-on="on" @click.capture="click">
    <span v-if="picking" class="card__tick card__tick--line"><Ic n="ph:check-bold" /></span>
    <NuxtLink class="tline__link" :to="`/title/${t.id}`" draggable="false" :role="picking ? 'checkbox' : undefined" :aria-checked="picking ? chosen : undefined">
      <span class="tline__img"><Art :src="t.poster ?? t.backdrop" :w="60" title="" /></span>
      <span class="tline__main"><span class="tline__name">{{ t.title }}</span><span class="tline__sub"><Dots :parts="[fmt.kind(t), t.year, t.kind === 'series' && t.seasonCount ? tr('n.seasons', t.seasonCount) : fmt.runtime(t.runtimeMs), t.genres.slice(0, 2).join(', ')]" /><DubMark v-if="t.dub" :dub="t.dub" /></span></span>
      <span class="tline__cell tline__cell--q">{{ t.height ? heightName(t.height) : '' }}</span>
      <span class="tline__cell"><Dots :parts="[]" :rating="t.rating" /></span>
      <span class="tline__cell tline__cell--date">{{ fmt.date(t.addedAt, { day: 'numeric', month: 'short', year: 'numeric' }) }}</span>
      <span class="tline__cell tline__cell--ic"><Ic v-if="watched" n="ph:check-circle-fill" :title="$t('title.watched')" /></span>
    </NuxtLink>
    <button v-if="!picking" class="icon-btn icon-btn--sm" type="button" :aria-label="$t('act.moreTitle', { title: t.title })" aria-haspopup="menu" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
  </div>
</template>
