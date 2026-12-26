<script setup lang="ts">
import type { OwnShelf } from '~/api/types'
// Что можно сделать со своей полкой
const props = defineProps<{ s: OwnShelf, /** уже в списке всех полок */ listed?: boolean }>()
const { t } = useI18n()
const ui = useUi()
const own = useOwnShelves()
const { busy, act } = useAct()
const [renaming, removing] = [ref(false), ref(false)]
const menu = (e: MouseEvent) => ui.openMenu(props.s.title, [
  { icon: 'ph:sliders-horizontal', label: t('myShelf.edit'), act: () => navigateTo(ownPath(props.s)) },
  { icon: 'ph:pencil-simple', label: t('myShelf.rename'), act: () => { renaming.value = true } },
  { icon: 'ph:house', label: t(props.s.home ? 'myShelf.offHome' : 'myShelf.toHome'), act: () => act(() => own.edit(props.s.id, { home: !props.s.home }), t(props.s.home ? 'myShelf.offHomeDone' : 'myShelf.toHomeDone', { name: props.s.title })) },
  ...(props.listed ? [] : [{ icon: 'ph:list-dashes', label: t('myShelf.all'), act: () => navigateTo('/settings/home#set-own') }]),
  { icon: 'ph:trash', label: t('myShelf.remove'), danger: true, act: () => { removing.value = true } },
], e.currentTarget as Element)
async function remove() { if (await act(() => own.remove(props.s.id))) removing.value = false }
</script>

<template>
  <button type="button" class="icon-btn icon-btn--sm" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: s.title })" @click="menu"><Ic n="ph:dots-three-bold" /></button>
  <ShelfDialog v-model:open="renaming" :shelf="s" />
  <Confirm v-model:open="removing" :title="$t('myShelf.removeQ', { name: s.title })" :text="$t('myShelf.removeText')" :action="$t('myShelf.remove')" :busy="busy" @confirm="remove" />
</template>
