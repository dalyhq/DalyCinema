<script setup lang="ts">
import { api } from '~/api/client'
const { locale } = useI18n()
const { s, save, bind } = useSettings()
const langs = bind('audioLangs')
const studios = bind('audioStudios')
const subMode = bind('subtitleMode')
const subLang = computed({ get: () => s.value.subtitleLang ?? '', set: (v) => { save({ subtitleLang: v || null }) } })
const CODES = ['ru', 'uk', 'en', 'ja', 'de', 'fr', 'es', 'it', 'ko', 'zh', 'pl']
const names = computed(() => new Intl.DisplayNames([locale.value], { type: 'language' }))
const cap = (x: string) => x[0]!.toUpperCase() + x.slice(1)
const langOptions = computed(() => CODES.map(c => ({ value: c, label: cap(names.value.of(c) ?? c) })))
const { data: studioList } = useLoad(() => api.get<{ id: string, name: string }[]>('/studios'))
</script>

<template>
  <section id="set-langs" class="sect"><h2 class="sect__title">{{ $t('settings.audio') }}</h2><p class="sect__lead">{{ $t('settings.audioNote') }}</p><OrderList v-model="langs" :label="$t('settings.audio')" :add="$t('settings.addLang')" :options="[{ value: 'orig', label: $t('settings.orig') }, ...langOptions]" /></section>
  <section id="set-studios" class="sect"><h2 class="sect__title">{{ $t('settings.studios') }}</h2><p class="sect__lead">{{ $t('settings.studiosNote') }}</p><OrderList v-model="studios" :label="$t('settings.studios')" :add="$t('settings.addStudio')" :options="(studioList ?? []).map(x => ({ value: x.id, label: x.name }))" /><p v-if="studioList && !studioList.length" class="field__hint">{{ $t('settings.noStudios') }}</p></section>
  <section class="sect"><h2 class="sect__title">{{ $t('tracks.subs') }}</h2>
    <SetRow id="subMode" :name="$t('settings.subMode')" :note="$t(`settings.sub.${subMode}Note`)"><Pick v-model="subMode" :label="$t('settings.subMode')" :options="(['auto', 'forced', 'always', 'off'] as const).map(v => ({ value: v, label: $t(`settings.sub.${v}`) }))" /></SetRow>
    <SetRow id="subLang" :name="$t('settings.subLang')"><Pick v-model="subLang" :label="$t('settings.subLang')" :options="[{ value: '', label: $t('settings.sameLang') }, ...langOptions]" /></SetRow></section>
  <section id="set-subStyle" class="sect"><h2 class="sect__title">{{ $t('subst.title') }}</h2><SubStyleForm /></section>
</template>
