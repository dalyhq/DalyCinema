<script setup lang="ts">
import type { AudioTrack, SubtitleStyle, SubtitleTrack } from '~/api/types'
import type { Player } from '~/composables/usePlayer'
import { api } from '~/api/client'
// Озвучка и субтитры одной панелью в две колонки (Netflix). Версия — в «Качестве» под шестерёнкой
const props = defineProps<{ p: Player }>()
const subLive = defineModel<SubtitleStyle | null>('subLive', { default: null })
const styling = ref(false)
const look = useTemplateRef<HTMLElement>('look')
async function toggleStyle() { styling.value = !styling.value; await nextTick(); if (styling.value) look.value?.firstElementChild?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }) }
const { t } = useI18n()
const auth = useAuth()
const ui = useUi()
const fmt = useFmt()
const { busy, act } = useAct()
const s = computed(() => props.p.session.value!)
const opts = useTrackOptions()
const audioId = computed({ get: () => props.p.audioId.value ?? undefined, set: (id) => { const a = findAudio(s.value.version, id); if (a && a.id !== props.p.audioId.value) { props.p.pickAudio(a); keep(a) } } })
const kept = computed({ get: () => props.p.audioKept.value, set: (on) => { if (on) props.p.keepAudio() } })
function keep(a: AudioTrack) { if (!s.value.extra) api.put(`/titles/${s.value.title.id}/prefs`, audioPrefs(a, s.value.version.audio)).catch(e => ui.toast(fmt.error(e))) }
const subId = computed({ get: () => props.p.subtitleId.value ?? OFF, set: id => props.p.pickSubtitle(s.value.subtitles.find(x => x.id === id) ?? null) })
const offset = computed({ get: () => props.p.subtitleOffset.value, set: (ms) => { const o = props.p.subtitleOffset; o.value = ms } })

// ─── Свой файл субтитров ───
const MAX = 5 * 1024 ** 2
const input = useTemplateRef<HTMLInputElement>('input')
const own = computed(() => (auth.canSubtitle && props.p.subtitle.value?.uploaded ? props.p.subtitle.value : null))
/** «Film.ru.srt» — русские: язык в имени файла пишут перед расширением */
const langOf = (name: string) => /[._ -](ru|rus|uk|ukr|en|eng|ja|jpn)(?:[._ -](?:forced|full|sdh))?\.\w+$/i.exec(name)?.[1]?.toLowerCase().slice(0, 2).replace('jp', 'ja')
async function add(e: Event) {
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  if (!file) return
  if (!/\.(srt|ass|ssa|vtt)$/i.test(file.name)) { ui.toast(t('subs.wrong')); return }
  if (file.size > MAX) { ui.toast(t('subs.big')); return }
  await act(async () => {
    const made = await api.upload<SubtitleTrack>(`/versions/${s.value.version.id}/subtitles`, file, { lang: langOf(file.name) ?? auth.me?.settings.subtitleLang ?? undefined, title: file.name.replace(/\.\w+$/, '').slice(0, 100) })
    await props.p.reopen({ subtitleTrackId: made.id })
  }, t('subs.added'))
}
/** Поиск раскрывается под кнопками; у другой версии — свой, поэтому закрываем */
const finding = ref(false)
watch(() => s.value.version.id, () => { finding.value = false })
const drop = () => act(async () => {
  await api.del(`/subtitles/${own.value!.id}`)
  await props.p.reopen({ subtitleTrackId: null })
}, t('subs.removed'))
</script>

<template>
  <div class="sheet__cols">
    <div><h3 class="sheet__title">{{ $t('tracks.audio') }}</h3><OptList v-model="audioId" sheet :label="$t('tracks.audio')" :options="opts.audio(s.version.audio)" /><MainAudio v-if="s.episode && !s.extra && s.version.audio.length > 1" v-model="kept" :title-id="s.title.id" :audio="p.audio.value ?? undefined" :tracks="s.version.audio" /></div>
    <div><h3 class="sheet__title">{{ $t('tracks.subs') }}</h3><OptList v-model="subId" sheet :label="$t('tracks.subs')" :options="opts.subs(s.subtitles)" />
      <div v-if="auth.canSubtitle" class="subs__acts"><button type="button" class="btn btn--text" :disabled="busy" @click="input?.click()"><Ic :n="busy ? 'ph:circle-notch' : 'ph:plus'" :class="{ spin: busy }" />{{ $t('subs.add') }}</button><button v-if="s.findSubtitles" type="button" class="btn btn--text" :aria-expanded="finding" @click="finding = !finding"><Ic n="ph:magnifying-glass" />{{ $t('subs.find') }}</button><button v-if="own" type="button" class="btn btn--text" :disabled="busy" @click="drop">{{ $t('subs.remove') }}</button><input ref="input" type="file" accept=".srt,.ass,.ssa,.vtt" class="hidden" @change="add"></div>
      <FindSubs v-if="finding && s.findSubtitles" :p="p" @done="finding = false" />
      <template v-if="p.subtitle.value && p.subtitle.value.format !== 'bitmap'"><h3 class="sheet__title mt-7!">{{ $t('subs.offset') }}</h3><OffsetField v-model="offset" :label="$t('subs.offset')" /><p class="field__hint mt-2">{{ $t('subs.offsetNote') }}</p></template>
    </div>
  </div>
  <template v-if="p.subtitle.value && p.subtitle.value.format !== 'bitmap'">
    <button type="button" class="btn btn--text -ml-2.5 mt-4" :aria-expanded="styling" @click="toggleStyle"><Ic n="ph:text-aa" />{{ $t('subst.title') }}</button>
    <div ref="look"><SubStyleForm v-if="styling" v-model:live="subLive" /></div>
  </template>
</template>
