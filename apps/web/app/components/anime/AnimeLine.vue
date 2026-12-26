<script setup lang="ts">
import type { AnimeInfo } from '~/api/types'
// Одна строка над сериями: сколько посмотрено и когда следующая или чем всё кончилось. Пока спрашиваем — место занято
const props = defineProps<{ info: AnimeInfo | null, asking: boolean, seen?: string | false | null | 0 }>()
const { t } = useI18n()
const fmt = useFmt()
const { relative, exact } = useAiring()
const next = computed(() => props.info?.next)
const name = computed(() => (!next.value ? '' : (next.value.season ?? 1) > 1 ? fmt.seasonEp(next.value.season, next.value.episode) : t('n.nth', { n: next.value.episode })))
const rest = computed(() => (props.info?.announced && props.info.status !== 'NOT_YET_RELEASED' ? t('anime.announced') : props.info?.status ? t(`anime.airing.${props.info.status}`) : ''))
</script>

<template>
  <p v-if="seen || next || rest || asking"><Dots :parts="[seen || null, !next && rest]" /><template v-if="next"><span v-if="seen" class="sep" aria-hidden="true"> · </span><b>{{ name }}</b> — {{ relative(next.airsAt) }}, {{ exact(next.airsAt) }}</template><span v-if="asking && !info" class="sk inline-block h-3 w-40 align-middle" :class="{ 'ml-3': seen }" /></p>
</template>
