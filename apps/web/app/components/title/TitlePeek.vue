<script setup lang="ts">
import type { DiscoverItem } from '~/api/types'
// Страница тайтла, пока сервер собирает настоящую: то, что уже известно с карточки
defineProps<{ d?: DiscoverItem | null }>()
const fmt = useFmt()
</script>

<template>
  <div class="page page--title" aria-busy="true"><div class="hero">
    <template v-if="d">
      <FadeImg v-if="d.backdropUrl" class="hero__img hero__img--peek" :srcset="imgWide(d.backdropUrl)" :sizes="WIDE" :src="imgUrl(d.backdropUrl, 1920)" />
      <div class="hero__scrim" aria-hidden="true" />
    </template>
    <button class="back only-phone" type="button" :aria-label="$t('act.back')" @click="$router.back()"><Ic n="ph:caret-left" /></button>
    <div class="hero__body">
      <template v-if="d">
        <h1 class="display" :class="headingSize(d.title)">{{ d.title }}</h1>
        <p class="meta"><Dots :parts="[fmt.kind(d), d.year, d.genres.slice(0, 2).join(', ')]" /></p>
        <div v-if="d.rating" class="scores"><span class="score"><Ic n="ph:star-fill" /><b>{{ fmt.rating(d.rating) }}</b></span></div>
      </template>
      <template v-else><div class="sk h-4 w-52" /><div class="sk mt-4 h-16 w-[28rem] max-w-full" /><div class="sk mt-5 h-4 w-72" /></template>
      <div class="sk mt-6 h-12 w-56 max-[699px]:w-full" />
      <p v-if="d?.overview" class="hero__overview">{{ d.overview }}</p>
    </div>
  </div></div>
</template>
