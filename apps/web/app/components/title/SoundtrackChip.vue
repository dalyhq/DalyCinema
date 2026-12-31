<script setup lang="ts">
import type { Soundtrack } from '~/api/types'
import { api } from '~/api/client'
// Музыка из этого кино, если в том же DalyHub есть DalyWave. Страница её не ждёт, а не ответили — чипа нет
const props = defineProps<{ titleId: string }>()
const auth = useAuth()
const { data } = useLoad(async s => (auth.methods?.hub ? (await api.get<{ soundtrack: Soundtrack | null }>(`/titles/${props.titleId}/soundtrack`, undefined, s)).soundtrack : null))
</script>

<template>
  <a v-if="data" class="chip mt-4 w-fit" :href="data.webUrl" target="_blank" rel="noopener" :title="[data.title, data.artist].filter(Boolean).join(' · ')"><Ic n="ph:music-notes" /><span>{{ $t('title.score') }}</span><Ic n="ph:arrow-square-out" /></a>
</template>
