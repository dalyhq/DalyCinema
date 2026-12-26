<script setup lang="ts">
import type { Kind } from '~/api/types'
// Тайтла на сервере ещё нет: заводим его с описанием и сезонами и открываем обычную страницу
const { provider, id, kind, anime, find } = useRoute().query as Record<string, string | undefined>
const item = { provider: provider ?? '', id: Number(id), kind: kind as Kind, anime: anime === '1' }
const ui = useUi()
const { adopt } = useDiscover()
const peek = ui.peek && discoverKey(ui.peek) === discoverKey(item) ? ui.peek : null
useHead({ title: peek?.title ?? '' })
const { error, pending, reload } = useLoad(async (signal) => {
  const titleId = await adopt(item)
  // Ушли, не дождавшись, — обратно не тянем
  if (!signal.aborted) await navigateTo({ path: `/title/${titleId}`, query: find ? { find } : {} }, { replace: true })
})
</script>

<template>
  <div v-if="error && !pending" class="page--plain"><ErrorBlock :error="error" @retry="reload" /></div>
  <TitlePeek v-else :d="peek" />
</template>
