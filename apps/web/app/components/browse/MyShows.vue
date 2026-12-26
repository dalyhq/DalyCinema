<script setup lang="ts">
import type { MyShow, Section, WatchStatus } from '~/api/types'
import { api } from '~/api/client'
// «Мои сериалы»: что включить, чего ещё нет на сервере и чего ждать. Нечего показать — полки нет
const props = defineProps<{ section: Section }>()
const emit = defineEmits<{ ready: [] }>()
const { t } = useI18n()
const ui = useUi()
const auth = useAuth()
const { put, ICONS } = useMarks()
const { setWatched } = useTitleActions()
const { data, pending, reload } = useLoad(s => api.get<MyShow[]>('/watching', { section: props.section }, s))
watch(pending, p => p || emit('ready'))

const label = (s: MyShow) => t(s.target?.state === 'resume' ? 'act.resumeTitle' : 'act.watchTitle', { title: s.title.title })
const page = (s: MyShow, find = false) => ({ path: `/title/${s.title.id}`, query: find ? { find: '1' } : {} })
async function move(s: MyShow, status: WatchStatus) {
  if (!await put(s.title.id, 'status', status)) return
  ui.toast(t('anime.moved', { title: s.title.title, status: t(`anime.status.${status}`) }))
  await reload()
}
function menu(s: MyShow, el: Element) {
  const target = s.target
  ui.openMenu(s.title.title, [
    ...(target ? [{ icon: 'ph:play', label: t(target.state === 'resume' ? 'act.resume' : 'act.watch'), act: () => navigateTo(watchLink(target)) }] : []),
    ...(target?.recall ? [{ icon: 'ph:clock-counter-clockwise', label: t('recall.act'), act: () => { ui.recalling = { titleId: s.title.id, title: s.title.title } } }] : []),
    ...(s.absent && auth.canFind ? [{ icon: 'ph:magnifying-glass', label: t('title.findRest'), act: () => navigateTo(page(s, true)) }] : []),
    { icon: 'ph:info', label: t('act.info'), act: () => navigateTo(page(s)) },
    ...(target?.episodeId ? [{ icon: 'ph:check-circle', label: t('act.watchedEp'), act: async () => { if (await setWatched(s.title, true, { episodeId: target.episodeId! })) await reload() } }] : []),
    { icon: ICONS.paused, label: t('mine.pause'), act: () => move(s, 'paused') },
    { icon: ICONS.dropped, label: t('mine.drop'), act: () => move(s, 'dropped') },
  ], el)
}
const { line } = useMyShows()
</script>

<template>
  <ShelfRow v-if="data?.length" class="mine" :title="$t('mine.title')">
    <div v-for="s in data" :key="s.title.id" class="card card--still card--continue" :class="`is-${showState(s)}`">
      <NuxtLink class="card__link" :to="s.target ? watchLink(s.target) : page(s)" draggable="false" :aria-label="s.target ? label(s) : undefined">
        <span class="card__media">
          <Art :src="s.still ?? s.title.backdrop ?? s.title.poster" :w="380" :title="s.title.title" />
          <span v-if="s.target" class="card__play"><Ic n="ph:play-fill" /></span>
          <ProgressLine v-if="s.target?.positionMs" class="progress--card" :value="s.target.positionMs / Math.max(1, s.target.durationMs)" />
        </span>
        <span class="card__title">{{ s.title.title }}</span>
        <span class="card__sub"><Dots :parts="line(s)" /></span>
      </NuxtLink>
      <button class="more-btn" type="button" :aria-label="$t('act.moreTitle', { title: s.title.title })" aria-haspopup="menu" @click="menu(s, $event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
    </div>
  </ShelfRow>
</template>
