<script setup lang="ts">
import type { AnimeInfo } from '~/api/types'
// Персонаж и тот, кто его озвучивает
defineProps<{ c: AnimeInfo['characters'][number] }>()
const Link = resolveComponent('NuxtLink')
</script>

<template>
  <div class="char">
    <span class="char__img"><Art :src="c.imageUrl" :w="120" title="" /></span>
    <span class="char__text">
      <span class="char__name">{{ c.name }}</span>
      <span class="char__role">{{ $t(c.main ? 'anime.lead' : 'anime.support') }}</span>
      <component :is="c.actor.personId ? Link : 'span'" v-if="c.actor" class="char__voice" :class="{ quiet: c.actor.personId }" :to="c.actor.personId ? `/person/${c.actor.personId}` : undefined">
        <img v-if="c.actor.photoUrl" :src="imgUrl(c.actor.photoUrl, 80)" alt="" loading="lazy" decoding="async"><span v-else class="char__mono" aria-hidden="true">{{ initials(c.actor.name) }}</span>
        <span><span class="sr-only">{{ $t('anime.voice') }}: </span>{{ c.actor.name }}</span>
      </component>
    </span>
  </div>
</template>
