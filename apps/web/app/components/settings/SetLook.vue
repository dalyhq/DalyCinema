<script setup lang="ts">
const { locale, locales } = useI18n()
const { choose } = useLanguage()
const { s, save, bind } = useSettings()
const lang = computed({ get: () => locale.value, set: (v) => { choose(v) } })
const calm = bind('reduceMotion')
const dates = bind('dates')
const now = new Date()
const catalog = (patch: Partial<typeof s.value.catalog>) => save({ catalog: patch })
</script>

<template>
  <section class="sect"><h2 class="sect__title">{{ $t('settings.interface') }}</h2>
    <SetRow id="lang" :name="$t('settings.lang')"><Pick v-model="lang" :label="$t('settings.lang')" :options="locales.map(l => ({ value: l.code, label: l.name ?? l.code }))" /></SetRow>
    <SetRow id="dates" :name="$t('settings.dates')"><Pick v-model="dates" :label="$t('settings.dates')" :options="(['auto', 'dmy', 'mdy', 'ymd'] as const).map(v => ({ value: v, label: v === 'auto' ? $t('settings.dateAuto') : dateBy(now, v) }))" /></SetRow>
    <SetRow id="calm" :name="$t('settings.calm')" :note="$t('settings.calmNote')"><Toggle v-model="calm" :label="$t('settings.calm')" /></SetRow></section>
  <section class="sect"><h2 class="sect__title">{{ $t('nav.catalog') }}</h2>
    <SetRow id="view" :name="$t('settings.view')"><Pick :model-value="s.catalog.view" :label="$t('settings.view')" :options="(['poster', 'thumb', 'list'] as const).map(v => ({ value: v, label: $t(`cat.views.${v}`) }))" @update:model-value="catalog({ view: $event })" /></SetRow>
    <SetRow id="size" :name="$t('settings.posterSize')"><Pick :model-value="s.catalog.size" :label="$t('settings.posterSize')" :options="(['s', 'm', 'l'] as const).map(v => ({ value: v, label: $t(`cat.sizes.${v}`) }))" @update:model-value="catalog({ size: $event })" /></SetRow></section>
</template>
