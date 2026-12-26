<script setup lang="ts">
import type { PlayerSettings } from '~/api/types'
const { t } = useI18n()
const fmt = useFmt()
const { s, save, bind } = useSettings()
const next = bind('autoplayNext')
const quality = bind('quality')
const spoil = bind('noSpoilers')
const SKIPS = ['recap', 'opening', 'ending', 'credits'] as const
const set = (patch: Partial<PlayerSettings>) => save({ player: patch })
const p = <K extends 'rememberSpeed' | 'autoFullscreen' | 'showRemaining'>(k: K) => computed({ get: () => s.value.player[k], set: v => set({ [k]: v }) })
const speed = p('rememberSpeed')
const full = p('autoFullscreen')
const remaining = p('showRemaining')
const steps = [5, 10, 15, 30, 60].map(n => ({ value: String(n * 1000), label: t('settings.sec', { n }) }))
const stills = computed(() => ['', '2', '3', '4', '6', '10'].map(v => ({ value: v, label: v ? t('settings.afterN', { n: v }) : t('settings.neverAsk') })))
const rates = computed(() => ['', '2', '4', '8', '15', '25', '40'].map(v => ({ value: v && String(Number(v) * 1e6), label: v ? t('pstat.mbit', { n: Number(v).toLocaleString(fmt.locale.value) }) : t('settings.noLimit') })))
/** Значение, которого нет в списке, всё равно показываем: его мог поставить другой клиент */
const withOwn = (list: { value: string, label: string }[], v: string, label: string) => (list.some(x => x.value === v) ? list : [...list, { value: v, label }])
const rate = (k: 'home' | 'away') => String(s.value.player.maxBitrate[k] ?? '')
</script>

<template>
  <section class="sect"><h2 class="sect__title">{{ $t('settings.inRow') }}</h2>
    <SetRow id="next" :name="$t('settings.next')" :note="$t('settings.nextNote')"><Toggle v-model="next" :label="$t('settings.next')" /></SetRow>
    <SetRow id="still" :name="$t('settings.still')" :note="$t('settings.stillNote')"><Pick :model-value="String(s.player.stillWatching ?? '')" :label="$t('settings.still')" :options="withOwn(stills, String(s.player.stillWatching ?? ''), $t('settings.afterN', { n: s.player.stillWatching }))" @update:model-value="set({ stillWatching: $event ? Number($event) : null })" /></SetRow>
    <SetRow id="spoil" :name="$t('spoil.title')" :note="$t('spoil.note')"><Toggle v-model="spoil" :label="$t('spoil.title')" /></SetRow>
  </section>
  <section class="sect"><h2 class="sect__title">{{ $t('settings.skips') }}</h2><p class="sect__lead">{{ $t('settings.skipNote') }}</p>
    <SetRow v-for="k in SKIPS" :id="k" :key="k" :name="$t(`settings.skip.${k}`)"><Pick :model-value="s.skip[k]" :label="$t(`settings.skip.${k}`)" :options="(['ask', 'auto', 'never'] as const).map(v => ({ value: v, label: $t(`settings.mode.${v}`) }))" @update:model-value="save({ skip: { [k]: $event } })" /></SetRow>
  </section>
  <section class="sect"><h2 class="sect__title">{{ $t('settings.controls') }}</h2>
    <SetRow id="back" :name="$t('settings.stepBack')"><Pick :model-value="String(s.player.skipBackMs)" :label="$t('settings.stepBack')" :options="withOwn(steps, String(s.player.skipBackMs), $t('settings.sec', { n: s.player.skipBackMs / 1000 }))" @update:model-value="set({ skipBackMs: Number($event) })" /></SetRow>
    <SetRow id="forward" :name="$t('settings.stepForward')"><Pick :model-value="String(s.player.skipForwardMs)" :label="$t('settings.stepForward')" :options="withOwn(steps, String(s.player.skipForwardMs), $t('settings.sec', { n: s.player.skipForwardMs / 1000 }))" @update:model-value="set({ skipForwardMs: Number($event) })" /></SetRow>
    <SetRow id="speed" :name="$t('settings.keepSpeed')" :note="$t('settings.keepSpeedNote')"><Toggle v-model="speed" :label="$t('settings.keepSpeed')" /></SetRow>
    <SetRow id="full" :name="$t('settings.autoFull')"><Toggle v-model="full" :label="$t('settings.autoFull')" /></SetRow>
    <SetRow id="remaining" :name="$t('settings.remaining')" :note="$t('settings.remainingNote')"><Toggle v-model="remaining" :label="$t('settings.remaining')" /></SetRow>
  </section>
  <section class="sect"><h2 class="sect__title">{{ $t('player.quality') }}</h2>
    <SetRow id="quality" :name="$t('settings.ceiling')" :note="$t('settings.qualityNote')"><Pick v-model="quality" :label="$t('player.quality')" :options="(['original', '1080', '720', '480'] as const).map(v => ({ value: v, label: v === 'original' ? $t('player.original') : `${v}p` }))" /></SetRow>
    <SetRow id="rateHome" :name="$t('settings.rateHome')" :note="$t('settings.rateHomeNote')"><Pick :model-value="rate('home')" :label="$t('settings.rateHome')" :options="withOwn(rates, rate('home'), $t('pstat.mbit', { n: Number(rate('home')) / 1e6 }))" @update:model-value="set({ maxBitrate: { ...s.player.maxBitrate, home: $event ? Number($event) : null } })" /></SetRow>
    <SetRow id="rateAway" :name="$t('settings.rateAway')" :note="$t('settings.rateAwayNote')"><Pick :model-value="rate('away')" :label="$t('settings.rateAway')" :options="withOwn(rates, rate('away'), $t('pstat.mbit', { n: Number(rate('away')) / 1e6 }))" @update:model-value="set({ maxBitrate: { ...s.player.maxBitrate, away: $event ? Number($event) : null } })" /></SetRow>
  </section>
</template>
