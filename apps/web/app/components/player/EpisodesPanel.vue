<script setup lang="ts">
import type { Episode, Season, TitleDetail } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ titleId: string, current: Episode, time: number }>()
defineEmits<{ pick: [e: Episode] }>()
const fmt = useFmt()
const season = ref(props.current.season)
watch(() => props.current.season, (s) => { season.value = s })
const { data: seasons } = useLoad(async (): Promise<Season[]> => (await api.get<TitleDetail>(`/titles/${props.titleId}`)).seasons)
const { data, error, reload } = useLoad(s => api.get<Episode[]>(`/titles/${props.titleId}/episodes`, { season: season.value }, s), [season, () => props.current.id])
const box = useTemplateRef<HTMLElement>('box')
watch(data, async () => { await nextTick(); box.value?.querySelector('.is-current')?.scrollIntoView({ block: 'center' }) })
</script>

<template>
  <div ref="box">
    <Pick v-if="seasons && seasons.length > 1" class="mb-3" :model-value="String(season)" :label="$t('title.season')" :options="seasons.map(s => ({ value: String(s.number), label: fmt.seasonName(s.number, s.name) }))" @update:model-value="season = Number($event)" />
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else class="eplist eplist--compact"><EpisodeRow v-for="e in data ?? []" :key="e.id" :e="e" :title-id="titleId" compact :current="e.id === current.id" :position-ms="e.id === current.id ? time : undefined" @pick="$emit('pick', e)" /></div>
  </div>
</template>
