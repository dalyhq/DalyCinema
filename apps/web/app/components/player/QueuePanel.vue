<script setup lang="ts">
import type { Playlist, PlaylistItem } from '~/api/types'
import { api } from '~/api/client'
// Очередь: нажать — перейти, потянуть — переставить; сохранить можно плейлистом
const emit = defineEmits<{ pick: [i: PlaylistItem] }>()
const queue = useQueue()
const ui = useUi()
const { t } = useI18n()
const { busy, act } = useAct()
const keys = computed({ get: () => queue.items.map(i => i.key), set: (v) => { queue.order(v) } })
const at = computed(() => queue.items.findIndex(i => i.key === queue.key))
const pick = (key: string) => { const i = queue.items.find(x => x.key === key); if (i) emit('pick', i) }
const save = () => act(async () => {
  const made = await api.post<Playlist>('/playlists', { title: queue.title || t('que.title'), items: queue.items.map(i => (i.episodeId ? { episodeId: i.episodeId } : { titleId: i.titleId })) })
  ui.toast(t('que.saved', { name: made.title }))
})
const REPEAT = ['off', 'all', 'one'] as const
const cycle = () => { queue.repeat = REPEAT[(REPEAT.indexOf(queue.repeat) + 1) % 3]! }
</script>

<template>
  <div>
    <p class="field__hint">{{ [queue.title, $t('que.at', { n: at + 1, total: queue.items.length })].filter(Boolean).join(' · ') }}</p>
    <div class="subs__acts mb-3!">
      <button type="button" class="btn btn--text" @click="queue.shuffle()"><Ic n="ph:shuffle" />{{ $t('que.shuffle') }}</button>
      <button type="button" class="btn btn--text" :class="{ 'text-fg!': queue.repeat !== 'off' }" @click="cycle"><Ic :n="queue.repeat === 'one' ? 'ph:repeat-once' : 'ph:repeat'" :class="{ 'text-amber': queue.repeat !== 'off' }" />{{ $t(`que.repeats.${queue.repeat}`) }}</button>
      <button type="button" class="btn btn--text" :disabled="busy" @click="save"><Ic n="ph:floppy-disk" />{{ $t('que.save') }}</button>
    </div>
    <PlayList v-model="keys" :items="queue.items" :current="queue.key" @pick="pick" />
  </div>
</template>
