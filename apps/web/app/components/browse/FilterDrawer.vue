<script setup lang="ts">
import type { FacetValue } from '~/api/types'
import type { Catalog } from '~/composables/useCatalog'
// Все фильтры сразу. Действуют тут же: сетка за панелью меняется, внизу — сколько нашлось
const props = defineProps<{ ctl: Catalog, total: number | null, libraries: { id: string, name: string }[], /** в каталоге серии, а не фильмы */ episodes?: boolean }>()
const open = defineModel<boolean>('open', { required: true })
const { t } = useI18n()
const { options } = useFacetNames()
const f = computed(() => props.ctl.filters.value)
const facets = computed(() => props.ctl.facets.value)
const FIRST = 10
const wide = reactive(new Set<string>())
const groups = computed(() => (['genres', 'resolution', 'dub', 'audioLang', 'subLang', 'studios', 'countries', 'tags', 'ageRatings'] as const).map((k) => {
  const list = facetsOf(facets.value, k)
  // Снятое с выдачи, но выбранное — показываем с нулём, иначе его не отменить
  const lost: FacetValue[] = f.value[k].filter(v => !list.some(x => x.value === v)).map(v => ({ value: v, name: facetName(v), count: 0 }))
  const all = options(k, [...lost, ...list])
  return { k, label: t(`cat.f.${k}`), all, shown: wide.has(k) || all.length <= FIRST + 2 ? all : all.filter((o, i) => i < FIRST || f.value[k].includes(o.value)) }
}).filter(g => g.all.length > (['ageRatings', 'countries', 'subLang', 'audioLang', 'resolution'].includes(g.k) ? 1 : 0) || f.value[g.k].length))
const seen = ['', 'unplayed', 'inProgress', 'watched'] as const
const status = ['', 'continuing', 'ended'] as const
const RATINGS = ['', '6', '7', '8', '9']
const without = computed({ get: () => f.value.withoutGenres, set: (v) => { props.ctl.set({ withoutGenres: v, genres: f.value.genres.filter(g => !v.includes(g)) }) } })
const genre = (v: string) => props.ctl.set({ genres: f.value.genres.includes(v) ? f.value.genres.filter(g => g !== v) : [...f.value.genres, v], withoutGenres: f.value.withoutGenres.filter(g => g !== v) })
</script>

<template>
  <Drawer v-model:open="open" :title="$t('cat.filters')">
    <section class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.seen') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.seen')"><button v-for="s in seen" :key="s" type="button" role="radio" class="chip" :aria-checked="f.seen === s" @click="ctl.set({ seen: s })">{{ $t(`cat.seen.${s || 'all'}`) }}</button></div>
      <div v-if="!ctl.plain.value" class="chips mt-2"><button type="button" class="chip" :aria-pressed="f.liked" @click="ctl.set({ liked: !f.liked })"><Ic :n="f.liked ? 'ph:heart-fill' : 'ph:heart'" />{{ $t('cat.liked') }}</button></div>
    </section>
    <section class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.years') }}</h3>
      <YearSpan :from="f.yearFrom" :to="f.yearTo" :min="facets?.years?.min" :max="facets?.years?.max" @change="ctl.set($event)" />
    </section>
    <section v-if="!ctl.plain.value" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.rating') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.rating')"><button v-for="r in RATINGS" :key="r" type="button" role="radio" class="chip" :aria-checked="f.minRating === r" @click="ctl.set({ minRating: r })">{{ r ? $t('cat.from', { n: r }) : $t('cat.any') }}</button></div>
    </section>
    <section v-if="!ctl.plain.value" class="fgroup"><h3 class="fgroup__t">{{ $t(episodes ? 'filt.lengthEp' : 'filt.length') }}</h3><LengthChips :from="f.minutesFrom" :to="f.minutesTo" :episodes="episodes" @change="ctl.set($event)" /></section>
    <section v-for="g in groups" :key="g.k" class="fgroup"><h3 class="fgroup__t">{{ g.label }}</h3>
      <div class="chips" role="group" :aria-label="g.label">
        <button v-for="o in g.shown" :key="o.value" type="button" class="chip" :aria-pressed="f[g.k].includes(o.value)" @click="g.k === 'genres' ? genre(o.value) : ctl.toggle(g.k, o.value)">{{ o.label }}<span v-if="o.count" class="chip__n">{{ o.count }}</span></button>
        <button v-if="g.k === 'resolution'" type="button" class="chip" :aria-pressed="f.hdr" @click="ctl.set({ hdr: !f.hdr })">HDR</button>
        <button v-if="g.k === 'dub'" type="button" class="chip" :aria-pressed="f.dubbed" @click="ctl.set({ dubbed: !f.dubbed })">{{ $t('filt.dubbed') }}</button>
        <button v-if="g.shown.length < g.all.length" type="button" class="chip chip--more" @click="wide.add(g.k)">{{ $t('cat.moreN', { n: g.all.length - g.shown.length }) }}</button>
      </div>
      <div v-if="g.k === 'genres' && !ctl.plain.value" class="mt-3"><PickMany v-model="without" :options="g.all" :label="$t('cat.f.withoutGenres')" :say="n => $t('filt.except', { name: n })" /></div>
    </section>
    <section v-if="episodes && !ctl.plain.value" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.status') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.status')"><button v-for="s in status" :key="s" type="button" role="radio" class="chip" :aria-checked="f.status === s" @click="ctl.set({ status: s })">{{ $t(`cat.status.${s || 'any'}`) }}</button></div>
    </section>
    <section v-if="libraries.length > 1 && !ctl.plain.value" class="fgroup"><h3 class="fgroup__t">{{ $t('cat.f.library') }}</h3>
      <div class="chips" role="radiogroup" :aria-label="$t('cat.f.library')"><button v-for="l in [{ id: '', name: $t('cat.anyLibrary') }, ...libraries]" :key="l.id" type="button" role="radio" class="chip" :aria-checked="f.library === l.id" @click="ctl.set({ library: l.id })">{{ l.name }}</button></div>
    </section>
    <template #foot><button type="button" class="btn btn--play" @click="open = false">{{ total == null ? $t('cat.show') : total ? $t('cat.showN', total) : $t('cat.none') }}</button><button v-if="ctl.count.value" type="button" class="btn btn--text" @click="ctl.clear()">{{ $t('filter.reset') }}</button></template>
  </Drawer>
</template>
