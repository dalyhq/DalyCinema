<script setup lang="ts">
import type { Kind, MetadataHit } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ q: string, kind?: Kind, year?: number | null, anime?: boolean }>()
defineEmits<{ pick: [hit: MetadataHit] }>()
const text = ref(props.q)
const asked = refDebounced(text, 350)
const { data, error, pending, reload } = useLoad(async s => (asked.value.trim() ? await api.get<MetadataHit[]>('/admin/metadata/search', { q: asked.value.trim(), kind: props.kind, anime: props.anime, year: asked.value === props.q ? props.year : null }, s) : []), [asked])
const NAMES = { tmdb: 'TMDB', anilist: 'AniList', tvmaze: 'TVmaze' }
</script>

<template>
  <input v-model="text" class="input mb-3" type="search" :placeholder="$t('admin.metaQuery')" :aria-label="$t('admin.metaQuery')">
  <ErrorBlock v-if="error" :error="error" @retry="reload" />
  <p v-else-if="pending && !data?.length" class="field__hint py-4">{{ $t('admin.searching') }}</p>
  <p v-else-if="!data?.length" class="field__hint py-4">{{ $t('admin.metaNone') }}</p>
  <button v-for="h in data ?? []" v-else :key="`${h.provider}${h.id}`" type="button" class="hit" @click="$emit('pick', h)">
    <img v-if="h.posterUrl" :src="h.posterUrl" alt="" loading="lazy" referrerpolicy="no-referrer"><span v-else class="hit__ph" />
    <span class="line__main"><span class="line__name">{{ h.title }}</span><span class="line__meta"><Dots :parts="[h.originalTitle !== h.title && h.originalTitle, h.year, NAMES[h.provider]]" /></span><span v-if="h.overview" class="line__meta line-clamp-2">{{ h.overview }}</span></span>
    <Ic n="ph:caret-right" class="text-fg-4" />
  </button>
</template>
