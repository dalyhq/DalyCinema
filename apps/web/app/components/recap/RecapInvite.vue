<script setup lang="ts">
import type { Home } from '~/api/types'
import { api } from '~/api/client'
// Приглашение посмотреть итоги года: одно на главной, пока не посмотрел и не закрыл
const props = defineProps<{ r: NonNullable<Home['recap']> }>()
const gone = ref(false)
function hide() {
  gone.value = true
  // Не вышло сказать серверу — карточка вернётся в следующий раз, и только
  api.put(`/recap/${props.r.year}/seen`).catch(() => {})
}
</script>

<template>
  <section v-if="!gone" class="rinv" :aria-label="r.text">
    <NuxtLink class="rinv__link" :to="`/recap/${r.year}`">
      <FadeImg v-if="r.art" class="rinv__img" :src="imgUrl(r.art, 1280)" :srcset="imgSet(r.art, 1280)" />
      <span class="rinv__text"><span class="rinv__title">{{ r.title }}</span><span class="rinv__sub">{{ r.text }}</span></span>
      <span class="rinv__go"><Ic n="ph:play-fill" />{{ $t('recap.watch') }}</span>
    </NuxtLink>
    <button type="button" class="icon-btn rinv__x" :aria-label="$t('recap.hide')" :title="$t('recap.hide')" @click="hide"><Ic n="ph:x" /></button>
  </section>
</template>
