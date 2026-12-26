<script setup lang="ts">
import type { PlayTarget } from '~/api/types'
// Одна строка под кнопками: что за серия и «Напомнить, что было»; после долгого перерыва — ещё и как давно это было
const props = defineProps<{ target: PlayTarget, title: string }>()
const ui = useUi()
const fmt = useFmt()
const auth = useAuth()
const recall = computed(() => props.target.recall)
/** Без спойлеров название серии, которую ещё не начинали, не показываем */
const name = computed(() => (props.target.state === 'resume' || (props.target.state !== 'rewatch' && !auth.prefs.noSpoilers) ? props.target.episodeTitle : null))
const show = () => { ui.recalling = { titleId: props.target.titleId, title: props.title } }
</script>

<template>
  <p v-if="recall || name" class="recall-line">
    <span v-if="name">«{{ name }}»</span>
    <span v-if="recall && isLongAgo(recall)">{{ $t('recall.last', { when: fmt.ago(recall) }) }}</span>
    <button v-if="recall" type="button" class="linkish" aria-haspopup="dialog" @click="show">{{ $t('recall.act') }}</button>
  </p>
</template>
