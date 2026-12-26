<script setup lang="ts">
import type { QualityProfile, ReleaseSource } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
const route = useRoute()
const id = route.params.id === 'new' ? null : route.params.id as string
const { t, locale } = useI18n()
const { busy, act } = useAct()

const HEIGHTS = [2160, 1080, 720, 480]
const SOURCES: ReleaseSource[] = ['bluray', 'web', 'hdtv', 'dvd']
const CODECS = ['hevc', 'av1', 'h264']
const LANGS = ['ru', 'uk', 'en', 'ja', 'de', 'fr', 'es', 'it', 'ko', 'zh', 'pl']
const blank = (): Omit<QualityProfile, 'id'> => ({ name: '', isDefault: false, heights: [1080, 720], upgradeTo: null, sources: [], langs: [], studioIds: [], requireLang: false, codecs: [], minSeeders: 1, maxGbPerHour: null, words: { require: [], ban: [], prefer: [] } })
const form = ref(blank())
const seeders = ref('1')
const maxGb = ref('')
const words = reactive({ require: '', ban: '', prefer: '' })
const { data: ready, error, reload } = useLoad(async () => {
  const p = id ? (await api.get<QualityProfile[]>('/admin/profiles')).find(x => x.id === id) : blank()
  if (!p) throw new ApiFailure(404, 'not_found', '')
  form.value = p
  seeders.value = String(p.minSeeders)
  maxGb.value = p.maxGbPerHour == null ? '' : String(p.maxGbPerHour)
  for (const k of ['require', 'ban', 'prefer'] as const) words[k] = p.words[k].join(', ')
  return p
})
const { data: studios } = useLoad(() => api.get<{ id: string, name: string }[]>('/studios'))
const names = computed(() => new Intl.DisplayNames([locale.value], { type: 'language' }))
const cap = (x: string) => x[0]!.toLocaleUpperCase(locale.value) + x.slice(1)
const heights = computed({ get: () => form.value.heights.map(String), set: (v) => { form.value.heights = v.map(Number) } })
const heightOptions = HEIGHTS.map(h => ({ value: String(h), label: heightName(h) }))
const upgrade = computed({ get: () => String(form.value.upgradeTo ?? ''), set: (v) => { form.value.upgradeTo = Number(v) || null } })
const flip = (s: ReleaseSource) => { const l = form.value.sources; form.value.sources = l.includes(s) ? l.filter(x => x !== s) : [...l, s] }

const save = async () => {
  const body = { ...form.value, name: form.value.name.trim(), minSeeders: Math.max(0, Math.round(Number(seeders.value)) || 0), maxGbPerHour: Number(maxGb.value.replace(',', '.')) || null, words: { require: splitWords(words.require), ban: splitWords(words.ban), prefer: splitWords(words.prefer) } }
  if (await act(() => (id ? api.patch(`/admin/profiles/${id}`, body) : api.post('/admin/profiles', body)), t('admin.saved'))) await navigateTo('/admin/profiles')
}
const removing = ref(false)
const remove = async () => { if (await act(() => api.del(`/admin/profiles/${id}`))) await navigateTo('/admin/profiles') }
</script>

<template>
  <div>
    <div class="page__head"><NuxtLink class="icon-btn -ml-3" to="/admin/profiles" :aria-label="$t('act.back')"><Ic n="ph:arrow-left" /></NuxtLink><h1 class="page__title page__title--keep">{{ id ? ready?.name ?? '' : $t('profile.newTitle') }}</h1><div v-if="id && ready && !ready.isDefault" class="page__end"><button type="button" class="btn btn--text" @click="removing = true"><Ic n="ph:trash" />{{ $t('act.delete') }}</button></div></div>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <form v-else-if="ready" class="max-w-[640px]" @submit.prevent="save">
      <label class="field"><span class="field__label">{{ $t('admin.libName') }}</span><input v-model="form.name" class="input" required></label>
      <div class="set mt-6"><span class="set__main"><span class="set__name">{{ $t('profile.isDefault') }}</span><span class="set__note">{{ $t('profile.isDefaultNote') }}</span></span><Toggle v-model="form.isDefault" :label="$t('profile.isDefault')" :disabled="ready.isDefault" /></div>
      <section class="sect"><h2 class="sect__title">{{ $t('player.quality') }}</h2><p class="sect__lead">{{ $t('profile.heightsNote') }}</p><OrderList v-model="heights" :label="$t('player.quality')" :add="$t('act.add')" :options="heightOptions" />
        <div class="set mt-6"><span class="set__main"><span class="set__name">{{ $t('profile.upgrade') }}</span><span class="set__note">{{ $t('profile.upgradeNote') }}</span></span><Pick v-model="upgrade" :label="$t('profile.upgrade')" :options="[{ value: '', label: $t('profile.noUpgrade') }, ...heightOptions]" /></div></section>
      <section class="sect"><h2 class="sect__title">{{ $t('tracks.audio') }}</h2><p class="sect__lead">{{ $t('profile.langsNote') }}</p><OrderList v-model="form.langs" :label="$t('settings.audio')" :add="$t('settings.addLang')" :options="LANGS.map(c => ({ value: c, label: cap(names.of(c) ?? c) }))" />
        <div v-if="form.langs.length" class="set mt-6"><span class="set__main"><span class="set__name">{{ $t('profile.requireLang') }}</span><span class="set__note">{{ $t('profile.requireLangNote') }}</span></span><Toggle v-model="form.requireLang" :label="$t('profile.requireLang')" /></div></section>
      <section v-if="studios?.length" class="sect"><h2 class="sect__title">{{ $t('settings.studios') }}</h2><p class="sect__lead">{{ $t('settings.studiosNote') }}</p><OrderList v-model="form.studioIds" :label="$t('settings.studios')" :add="$t('settings.addStudio')" :options="studios.map(s => ({ value: s.id, label: s.name }))" /></section>
      <section class="sect"><h2 class="sect__title">{{ $t('profile.sources') }}</h2><p class="sect__lead">{{ $t('profile.sourcesNote') }}</p><div class="chips"><button v-for="s in SOURCES" :key="s" type="button" class="chip" :aria-pressed="form.sources.includes(s)" @click="flip(s)">{{ $t(`profile.source.${s}`) }}</button></div></section>
      <details class="fold mt-8"><summary>{{ $t('source.fine') }}<Ic n="ph:caret-down" /></summary><div class="form mt-3">
        <div class="form__row"><label class="field"><span class="field__label">{{ $t('profile.minSeeders') }}</span><input v-model="seeders" class="input input--sm" inputmode="numeric"></label><label class="field"><span class="field__label">{{ $t('profile.maxGb') }}</span><input v-model="maxGb" class="input input--sm" inputmode="decimal" :placeholder="$t('admin.noLimit')"></label></div>
        <label v-for="k in (['require', 'ban', 'prefer'] as const)" :key="k" class="field"><span class="field__label">{{ $t(`profile.words.${k}`) }}</span><input v-model="words[k]" class="input input--sm" spellcheck="false"></label><p class="field__hint -mt-2">{{ $t('profile.wordsNote') }}</p>
        <div><p class="field__label">{{ $t('profile.codecs') }}</p><p class="field__hint mb-2">{{ $t('profile.codecsNote') }}</p><OrderList v-model="form.codecs" :label="$t('profile.codecs')" :add="$t('act.add')" :options="CODECS.map(c => ({ value: c, label: codecName(c) }))" /></div>
      </div></details>
      <div class="form__actions mt-8"><button class="btn btn--play" :disabled="busy || !form.name.trim() || !form.heights.length">{{ $t('act.save') }}</button><span v-if="!form.heights.length" class="field__hint">{{ $t('profile.noHeights') }}</span></div>
    </form>
    <Confirm v-model:open="removing" :title="$t('profile.removeQ', { name: ready?.name })" :text="$t('profile.removeText')" :action="$t('act.delete')" :busy="busy" @confirm="remove" />
  </div>
</template>
