<script setup lang="ts">
import type { Premiere, TitleDetail } from '~/api/types'
// Фильм ещё не вышел в хорошем качестве: когда ждать и колокольчик
const props = defineProps<{ title: TitleDetail, p: Premiere, tmdb: number }>()
const { busy, waiting, wait, when } = useWait()
const on = computed(() => waiting(props.tmdb, props.p))
</script>

<template>
  <div class="status">
    <p class="status__text"><span><Dots :parts="p.showing ? [$t('film.only'), p.home && when(p)] : [$t('film.notYet'), when(p)]" /></span></p>
    <!-- Одобренная заявка и так сообщит, когда фильм появится -->
    <button v-if="title.request?.state !== 'approved'" type="button" class="btn btn--text" :disabled="busy" :aria-pressed="on" @click="wait(tmdb, p, async () => title.id)">{{ $t(on ? 'film.reminding' : 'film.remind') }}</button>
  </div>
</template>
