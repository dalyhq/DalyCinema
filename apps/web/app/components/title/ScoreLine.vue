<script setup lang="ts">
import type { ScoreFrom, TitleDetail, TitleFriend } from '~/api/types'
// Оценки служб и друзья одной тихой строкой; своя ставится кнопкой в ряду действий
const props = defineProps<{ title: TitleDetail, friends: TitleFriend[] }>()
const ui = useUi()
const fmt = useFmt()
const { setScore } = useMarks()
const value = (n: number, max: number) => (max === 100 ? `${Math.round(n)} %` : decimal(n, fmt.locale.value))
const mine = computed(() => ui.score(props.title))
const liked = computed(() => ui.liked(props.title))
/** Прежний сервер отдельных оценок не присылает: остаётся общая */
const list = computed(() => (props.title.ratings?.length ? props.title.ratings : props.title.rating ? [{ source: '', name: '', value: props.title.rating, max: 10 } as ScoreFrom] : []))
const pals = computed(() => friendsScore(props.friends))

// Досмотрел до конца — спрашиваем один раз, здесь же и без окон поверх видео
const asked = useLocalStorage<string[]>('dc_scored', [])
const asking = ref(false)
const scale = useTemplateRef('scale')
function finish() { asking.value = false }
watch(() => [ui.finished, props.title.myStatus] as const, ([id, status]) => {
  if (id !== props.title.id || (props.title.kind === 'series' && status !== 'completed')) return
  ui.finished = null
  if (mine.value || liked.value || asked.value.includes(id)) return
  asked.value = [...asked.value.slice(-199), id]
  asking.value = true
}, { immediate: true })
</script>

<template>
  <div class="scores">
    <component :is="r.url ? 'a' : 'span'" v-for="r in list" :key="r.source" class="score" :href="r.url ?? undefined" :target="r.url ? '_blank' : undefined" :rel="r.url ? 'noopener noreferrer' : undefined" :title="r.votes ? $t('title.votes', { n: r.votes.toLocaleString(fmt.locale.value) }) : undefined"><Ic v-if="!r.name" n="ph:star-fill" /><b>{{ value(r.value, r.max) }}</b><PluginIcon v-if="r.icon" :icon="r.icon" ability="metadata" :size="20" /><template v-if="r.name">{{ r.name }}</template></component>
    <span class="scores__pals"><b v-if="pals">{{ value(pals.value, 10) }}</b><slot /></span>
  </div>
  <div v-if="asking" class="scoreask" role="group" :aria-label="$t('score.ask')">
    <p class="scoreask__head">{{ $t('score.ask') }}<button class="icon-btn icon-btn--sm" type="button" :aria-label="$t('score.later')" :title="$t('score.later')" @click="finish"><Ic n="ph:x" /></button></p>
    <ScoreScale ref="scale" :score="null" :name="props.title.title" @pick="finish(); setScore(title, $event)" />
  </div>
</template>
