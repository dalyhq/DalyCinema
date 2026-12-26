<script setup lang="ts">
import type { AudioTrack } from '~/api/types'
import { api } from '~/api/client'
// Основная озвучка сериала: видно, запомнена ли она, а если играет подобранная сама — её можно закрепить
const props = defineProps<{ titleId: string, audio?: AudioTrack, tracks: AudioTrack[] }>()
const kept = defineModel<boolean>({ required: true })
const { t } = useI18n()
const { busy, act } = useAct()
const keep = () => props.audio && act(async () => {
  await api.put(`/titles/${props.titleId}/prefs`, audioPrefs(props.audio!, props.tracks))
  kept.value = true
}, t('tracks.mainSaved'))
</script>

<template>
  <p v-if="kept" class="main-audio" role="status"><Ic n="ph:check" />{{ $t('tracks.main') }}</p>
  <button v-else-if="audio" type="button" class="btn btn--ghost btn--sm mt-4" :disabled="busy" @click="keep"><Ic n="ph:push-pin" /><span>{{ $t('tracks.makeMain') }}</span></button>
</template>
