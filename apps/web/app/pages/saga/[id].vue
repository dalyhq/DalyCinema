<script setup lang="ts">
import type { SagaDetail, SagaPart } from '~/api/types'
import { api } from '~/api/client'
// Сага: все части по порядку, сколько посмотрено и какая следующая
const id = useRoute().params.id as string
const ui = useUi()
const { t } = useI18n()
const { lower } = useFmt()
const { idOf, link, menu } = useDiscover()
const { when, day } = useWait()
const { data, error, reload } = useLoad(() => api.get<SagaDetail>(`/sagas/${id}`))
useHead({ title: () => data.value?.name ?? '' })
const next = computed(() => data.value?.parts.findIndex(p => p.item.provider === data.value!.next?.item.provider && p.item.id === data.value!.next.item.id && p.item.titleId === data.value!.next.item.titleId) ?? -1)
const play = computed(() => { const p = data.value?.next; return p?.item.available ? watchLink({ titleId: idOf(p.item)! }) : null })
const wide = (p: SagaPart) => (p.item.premiere ? when(p.item.premiere) : p.date && !p.out ? day(p.date) : null)
/** Следующую называет кнопка сверху, просмотренную — галочка: словами говорим только о том, чего нет */
const note = (p: SagaPart) => (p.watched || p.item.available || !p.out ? '' : t('title.notOnServer'))
</script>

<template>
  <div v-if="error && !data" class="page--plain"><ErrorBlock :error="error" @retry="reload" /></div>
  <div v-else class="page page--saga" :aria-busy="!data">
    <section class="hero" :aria-label="data?.name">
      <FadeImg v-if="data?.backdropUrl" class="hero__img" :srcset="imgWide(data.backdropUrl)" :sizes="WIDE" :src="imgUrl(data.backdropUrl, 1920)" fetchpriority="high" />
      <div class="hero__scrim" aria-hidden="true" />
      <button class="back only-phone" type="button" :aria-label="$t('act.back')" @click="$router.back()"><Ic n="ph:caret-left" /></button>
      <div v-if="data" class="hero__body">
        <h1 class="display" :class="headingSize(data.name)">{{ data.name }}</h1>
        <p class="meta"><Dots :parts="[$t('film.saga'), data.watched ? lower($t('film.seenOf', { n: data.watched, total: data.total })) : $t('film.parts', data.total)]" /></p>
        <div class="actions actions--title">
          <NuxtLink v-if="data.next && play" class="btn btn--play" :to="play"><Ic n="ph:play-fill" /><span>{{ $t(data.next.progress ? 'film.goOn' : 'film.watch', { n: next + 1 }) }}</span></NuxtLink>
          <NuxtLink v-else-if="data.next" class="btn btn--ghost" :to="link(data.next.item)" @click="ui.peek = data.next.item"><span>{{ $t('film.open', { n: next + 1 }) }}</span></NuxtLink>
          <p v-else class="hero__none">{{ $t('film.all') }}</p>
        </div>
      </div>
    </section>
    <ol v-if="data" class="parts">
      <li v-for="(p, i) in data.parts" :key="`${discoverKey(p.item)}-${p.item.titleId}`" class="part" :class="{ 'is-next': i === next, 'is-later': !p.out }">
        <NuxtLink class="part__link" :to="link(p.item)" @click="ui.peek = p.item">
          <span class="part__num">{{ i + 1 }}</span>
          <span class="part__img"><Art :src="p.item.posterUrl ?? p.item.backdropUrl" :w="120" title="" /></span>
          <span class="part__main">
            <span class="part__title">{{ p.item.title }}</span>
            <span class="part__sub"><Dots :parts="[p.item.year, wide(p)]" :rating="p.out ? p.item.rating : null" /></span>
            <span v-if="note(p)" class="part__note only-phone">{{ note(p) }}</span>
            <span v-if="p.item.overview" class="part__text">{{ p.item.overview }}</span>
          </span>
          <span class="part__state"><span v-if="p.watched" role="img" :aria-label="$t('title.watched')"><Ic n="ph:check-circle-fill" /></span><span v-else class="only-desktop">{{ note(p) }}</span></span>
          <ProgressLine v-if="p.progress" class="part__progress" :value="p.progress" />
        </NuxtLink>
        <button class="icon-btn icon-btn--sm" type="button" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: p.item.title })" @click="menu(p.item, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
      </li>
    </ol>
  </div>
</template>
