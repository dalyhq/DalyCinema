<script setup lang="ts">
import type { DiscoverItem, ExplorePage, ExploreShelf, Section } from '~/api/types'
import { api } from '~/api/client'
// Одна полка вместо нескольких похожих: остальные берём, когда на них переключились
const props = defineProps<{ shelf: ExploreShelf, section?: Section }>()
const emit = defineEmits<{ pick: [p: { id: string, items: DiscoverItem[] }] }>()
const { t } = useI18n()
const { act } = useAct()
const el = useTemplateRef<HTMLElement>('el')
const all = computed(() => (props.shelf.tabs?.length ? props.shelf.tabs : props.shelf.choices ?? []))
const now = ref(props.shelf.id)
const got: Record<string, DiscoverItem[]> = { [props.shelf.id]: props.shelf.items }
async function pick(id: string, button: EventTarget | null) {
  const was = now.value
  now.value = id
  ;(button as Element | null)?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  if (!got[id] && !await act(async () => { got[id] = (await api.get<ExplorePage>(`/explore/${id}`, { section: props.section ?? 'all' })).items })) { if (now.value === id) now.value = was; return }
  if (now.value !== id) return
  emit('pick', { id, items: got[id]! })
  // Иначе браузер удержит на месте карточку, что была на экране
  await nextTick()
  el.value?.closest('.shelf')?.querySelector('.row')?.scrollTo({ left: 0 })
}
</script>

<template>
  <div ref="el" class="seg" :class="{ 'seg--tabs': shelf.tabs?.length }" role="radiogroup" :aria-label="shelf.tabs?.length ? shelf.title : t('film.byTime')"><button v-for="c in all" :key="c.id" type="button" role="radio" :aria-checked="now === c.id" @click="pick(c.id, $event.currentTarget)">{{ c.title }}</button></div>
</template>
