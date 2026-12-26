<script setup lang="ts">
import type { TitleDetail } from '~/api/types'
// Своя оценка в ряду кнопок: окошко со шкалой одно на весь сайт (ScoreHost)
const props = defineProps<{ title: TitleDetail }>()
const ui = useUi()
const { t } = useI18n()
const mine = computed(() => ui.score(props.title))
const liked = computed(() => ui.liked(props.title))
const text = computed(() => (mine.value ? t('score.outOf', { n: mine.value }) : t(liked.value ? (liked.value > 0 ? 'score.liked' : 'score.disliked') : 'score.rate')))
const icon = computed(() => (mine.value ? 'ph:star-fill' : liked.value ? (liked.value > 0 ? 'ph:thumbs-up-fill' : 'ph:thumbs-down-fill') : 'ph:star'))
</script>

<template>
  <button class="round-btn round-btn--label" :class="{ 'is-on': mine || liked, 'round-btn--n': mine }" type="button" aria-haspopup="dialog" :title="text" :aria-label="mine ? t('score.change', { n: mine }) : text" @click="ui.openScore(title, $event.currentTarget as Element)"><Ic :n="icon" /><b v-if="mine" aria-hidden="true">{{ mine }}</b><span>{{ text }}</span></button>
</template>
