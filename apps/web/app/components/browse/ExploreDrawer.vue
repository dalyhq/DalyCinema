<script setup lang="ts">
import type { Brand, ExploreFields, Section } from '~/api/types'
// Все фильтры «всего кино». Полей, которых провайдер не знает, здесь нет
const props = defineProps<{ ctl: ExploreCtl, fields: ExploreFields | null, section: Section, brands?: Brand[], kinds?: { value: string, label: string }[], count: number, /** «Показать около 1 200» */ show: string }>()
const open = defineModel<boolean>('open', { required: true })
const { t, locale } = useI18n()
const { country } = useFilters()
const f = computed(() => props.ctl.f.value)
const genres = computed(() => (props.fields?.genres ?? []).map(g => ({ value: g.id, label: g.name })))
const without = computed({ get: () => f.value.withoutGenres, set: (v) => { props.ctl.set({ withoutGenres: v, genres: f.value.genres.filter(g => !v.includes(g)) }) } })
const toggle = (id: string) => props.ctl.set({ genres: f.value.genres.includes(id) ? f.value.genres.filter(g => g !== id) : [...f.value.genres, id], withoutGenres: f.value.withoutGenres.filter(g => g !== id) })
const one = (k: 'country' | 'studio') => computed({ get: () => f.value[k], set: (v) => { props.ctl.set({ [k]: v }) } })
const [land, studio] = [one('country'), one('studio')]
const countries = computed(() => [{ value: '', label: t('filt.anyCountry') }, ...(props.fields?.countries ?? []).map(c => ({ value: c, label: country(c) })).sort((a, b) => a.label.localeCompare(b.label, locale.value))])
const studios = computed(() => [{ value: '', label: t('filter.anyStudio') }, ...(props.brands ?? []).map(b => ({ value: b.id, label: b.name }))])
const RATINGS = ['', '6', '7', '8', '9']
const STATUS = ['', 'continuing', 'ended'] as const
</script>

<template>
  <Drawer v-model:open="open" :title="$t('cat.filters')">
    <section v-if="kinds" class="fgroup"><h3 class="fgroup__t">{{ $t('filter.kind') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('filter.kind')"><button v-for="k in kinds" :key="k.value" type="button" role="radio" class="chip" :aria-checked="f.kind === k.value" @click="ctl.set({ kind: k.value })">{{ k.label }}</button></div>
    </section>
    <section v-if="genres.length" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.genres') }}</h3>
      <div class="chips" role="group" :aria-label="$t('cat.f.genres')"><button v-for="g in genres" :key="g.value" type="button" class="chip" :aria-pressed="f.genres.includes(g.value)" @click="toggle(g.value)">{{ g.label }}</button></div>
      <div class="mt-3"><PickMany v-model="without" :options="genres" :label="$t('cat.f.withoutGenres')" :say="n => $t('filt.except', { name: n })" /></div>
    </section>
    <section class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.years') }}</h3><YearSpan :from="f.yearFrom" :to="f.yearTo" @change="ctl.set($event)" /></section>
    <section class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.rating') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.rating')"><button v-for="r in RATINGS" :key="r" type="button" role="radio" class="chip" :aria-checked="f.minRating === r" @click="ctl.set({ minRating: r })">{{ r ? $t('cat.from', { n: r }) : $t('cat.any') }}</button></div>
    </section>
    <section class="fgroup"><h3 class="fgroup__t">{{ $t(section === 'series' || section === 'anime' ? 'filt.lengthEp' : 'filt.length') }}</h3><LengthChips :from="f.minutesFrom" :to="f.minutesTo" :episodes="section === 'series' || section === 'anime'" @change="ctl.set($event)" /></section>
    <section v-if="fields?.status" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.status') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.status')"><button v-for="s in STATUS" :key="s" type="button" role="radio" class="chip" :aria-checked="f.status === s" @click="ctl.set({ status: s })">{{ $t(`cat.status.${s || 'any'}`) }}</button></div>
    </section>
    <section v-if="countries.length > 1" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.countries') }}</h3><Pick v-model="land" :options="countries" :label="$t('cat.f.countries')" neutral="" /></section>
    <section v-if="studios.length > 1" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.studios') }}</h3><Pick v-model="studio" :options="studios" :label="$t('cat.f.studios')" neutral="" /></section>
    <section class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.seen') }}</h3>
      <div class="chips"><button type="button" class="chip" :aria-pressed="f.unseen" @click="ctl.set({ unseen: !f.unseen })">{{ $t('cat.seen.unplayed') }}</button></div>
    </section>
    <template #foot><button type="button" class="btn btn--play" @click="open = false">{{ show }}</button><button v-if="count" type="button" class="btn btn--text" @click="ctl.clear()">{{ $t('filter.reset') }}</button></template>
  </Drawer>
</template>
