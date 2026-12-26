<script setup lang="ts">
import type { TitleDetail } from '~/api/types'
// Свой статус на месте кнопки «В список»: «В планах» и есть список, поэтому вторая кнопка о том же не нужна
const props = defineProps<{ title: TitleDetail }>()
const emit = defineEmits<{ changed: [] }>()
const { statusMenu, ICONS } = useMarks()
const status = computed(() => props.title.myStatus)
</script>

<template>
  <button class="btn btn--ghost" :class="{ 'is-on': status }" type="button" aria-haspopup="menu" :aria-label="status ? `${$t('anime.statusLabel')}: ${$t(`anime.status.${status}`)}` : undefined" @click="statusMenu(title.title, async () => title.id, $event.currentTarget as Element, { now: status, done: () => emit('changed') })">
    <Ic :n="status ? ICONS[status] : 'ph:plus'" /><span>{{ $t(status ? `anime.status.${status}` : 'title.toList') }}</span><Ic n="ph:caret-down" class="btn__caret" />
  </button>
</template>
