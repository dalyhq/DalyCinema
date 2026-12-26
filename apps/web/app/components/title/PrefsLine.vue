<script setup lang="ts">
import type { Selection, TitlePrefs, Version } from '~/api/types'
import { api } from '~/api/client'
// Выбор до запуска (Jellyfin): одна строка с текущим выбором, раскрывается в три колонки
const props = defineProps<{ titleId: string, series: boolean, versions: Version[], prefs: TitlePrefs }>()
const selection = defineModel<Selection>({ required: true })
const open = defineModel<boolean>('open', { required: true })
const fmt = useFmt()
const ui = useUi()
const version = computed(() => props.versions.find(v => v.id === selection.value.versionId) ?? props.versions[0])
const audio = computed(() => findAudio(version.value, selection.value.audioTrackId))
const sub = computed(() => findSubtitle(version.value, selection.value.subtitleTrackId))
async function save(patch: TitlePrefs, next: Partial<Selection>) {
  const was = selection.value
  selection.value = { ...was, ...next }
  try { await api.put(`/titles/${props.titleId}/prefs`, patch) }
  catch (e) { selection.value = was; ui.toast(fmt.error(e)) }
}
const audioId = computed({ get: () => audio.value?.id, set: (id) => { const a = findAudio(version.value, id); if (a) { kept.value = true; save(audioPrefs(a, version.value!.audio), { audioTrackId: a.id }) } } })
const kept = ref(props.prefs.audioIndex != null)
const subId = computed({ get: () => sub.value?.id ?? OFF, set: (id) => { const s = findSubtitle(version.value, id); save(subtitlePrefs(s), { subtitleTrackId: s?.id ?? null }) } })
const versionId = computed({ get: () => version.value?.id, set: (id) => {
  const v = props.versions.find(x => x.id === id)
  if (v) save(versionPrefs(v), { versionId: v.id, audioTrackId: matchAudio(v.audio, audio.value)?.id, subtitleTrackId: matchSubtitle(v.subtitles, sub.value)?.id ?? null })
} })
const opts = useTrackOptions()
defineExpose({ version })
</script>

<template>
  <button v-if="version" class="prefs" :class="{ 'is-open': open }" type="button" :aria-expanded="open" aria-controls="prefs-panel" @click="open = !open">
    <span class="prefs__text"><span><b>{{ $t('tracks.audio') }}</b> {{ fmt.audioShort(audio) }}</span><span><b>{{ $t('tracks.subs') }}</b> {{ fmt.subShort(sub) }}</span><span>{{ version.label }}</span></span>
    <Ic n="ph:caret-down" class="prefs__caret" />
  </button>
  <Teleport defer to="#prefs-slot">
    <section v-if="open && version" id="prefs-panel" class="prefs-panel" :aria-label="$t('tracks.all')">
      <div class="prefs-panel__cols">
        <div><h3 class="sheet__title">{{ $t('tracks.audio') }}</h3><OptList v-model="audioId" :label="$t('tracks.audio')" :options="opts.audio(version.audio)" /><MainAudio v-if="series && version.audio.length > 1" v-model="kept" :title-id="titleId" :audio="audio" :tracks="version.audio" /></div>
        <div><h3 class="sheet__title">{{ $t('tracks.subs') }}</h3><OptList v-model="subId" :label="$t('tracks.subs')" :options="opts.subs(version.subtitles)" /></div>
        <div><h3 class="sheet__title">{{ $t('tracks.version') }}</h3><OptList v-model="versionId" :label="$t('tracks.version')" :options="opts.versions(versions)" /></div>
      </div>
    </section>
  </Teleport>
</template>
