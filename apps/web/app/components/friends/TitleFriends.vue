<script setup lang="ts">
import type { TitleFriend } from '~/api/types'
import { api } from '~/api/client'
// Кто из друзей смотрел: лица и имена в конце строки оценок, подробности — по нажатию
const props = defineProps<{ titleId: string }>()
const { t } = useI18n()
const ui = useUi()
const list = defineModel<TitleFriend[]>({ default: () => [] })
onMounted(async () => { try { list.value = await api.get<TitleFriend[]>(`/titles/${props.titleId}/friends`) } catch { /* сервер старше сайта или связи нет: строка не обязательна */ } })
const state = (f: TitleFriend) => (f.state === 'watching' && f.last ? t('friends.at', { code: episodeCode(f.last.season, f.last.number) }) : t(`friends.state.${f.state}`))
const label = computed(() => {
  const seen = list.value.filter(f => f.state !== 'planned')
  // Отложившие на потом — ещё не зрители
  const [a, b] = seen
  if (!a) return t('friends.later', { names: list.value.slice(0, 2).map(f => f.name).join(', ') })
  if (!b) return `${a.name}: ${state(a)}`
  return seen.length === 2 ? t('friends.two', { a: a.name, b: b.name }) : t('friends.many', { a: a.name, b: b.name, n: seen.length - 2 })
})
const icon = (f: TitleFriend) => (f.liked > 0 ? 'ph:thumbs-up' : f.liked < 0 ? 'ph:thumbs-down' : f.state === 'planned' ? 'ph:bookmark-simple' : f.state === 'watched' ? 'ph:check-circle' : 'ph:play-circle')
const show = (el: Element) => ui.openMenu(t('friends.title'), list.value.map(f => ({ icon: icon(f), label: `${f.name}: ${state(f)}`, count: f.score ?? undefined, act: () => navigateTo(`/friends/${f.id}`) })), el)
</script>

<template>
  <button v-if="list.length" type="button" class="seenby" aria-haspopup="menu" @click="show($event.currentTarget as Element)"><span class="seenby__faces"><span v-for="f in list.slice(0, 3)" :key="f.id" class="avatar"><Face :name="f.name" :src="f.avatarUrl" /></span></span><span>{{ label }}</span></button>
</template>
