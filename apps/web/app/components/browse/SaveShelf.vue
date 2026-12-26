<script setup lang="ts">
import type { OwnShelf } from '~/api/types'
// Отбор на экране можно оставить полкой, а у открытой своей полки — поправить
const props = defineProps<Pick<OwnShelf, 'section' | 'source'> & { query: Record<string, string>, chips: FilterChip[] }>()
const { t } = useI18n()
const { lower } = useFmt()
const route = useRoute()
const own = useOwnShelves()
const { busy, act } = useAct()
const naming = ref(false)
own.ready()
const text = computed(() => new URLSearchParams(props.query).toString())
/** Название, если человек не придумает своё: «Драма, комедия, 2020-е» */
const name = computed(() => props.chips.filter(c => c.what).slice(0, 3).map((c, i) => (i ? lower(c.label) : c.label)).join(', '))
const opened = computed(() => own.list.find(s => s.id === route.query.shelf && s.source === props.source))
const changed = computed(() => !!opened.value && !sameQuery(opened.value.query, text.value))
const update = () => act(() => own.edit(opened.value!.id, { query: text.value }), t('myShelf.updated', { name: opened.value!.title }))
const made = (s: OwnShelf) => navigateTo({ query: { ...route.query, shelf: s.id } }, { replace: true })
</script>

<template>
  <button v-if="changed" type="button" class="btn btn--text" :disabled="busy" @click="update">{{ $t('myShelf.update') }}</button>
  <button v-if="!opened || changed" type="button" class="btn btn--text" :aria-label="$t(changed ? 'myShelf.another' : 'myShelf.save')" @click="naming = true"><span class="only-desktop">{{ $t(changed ? 'myShelf.another' : 'myShelf.save') }}</span><span class="only-phone"><Ic n="ph:bookmark-simple" /></span></button>
  <ShelfDialog v-model:open="naming" :draft="{ section, source, query: text, title: name }" @saved="made" />
</template>
