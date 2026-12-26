<script setup lang="ts">
import type { DiscoverItem, Home } from '~/api/types'
// Витрина: обычно из всего кино, без него — из библиотеки
const props = defineProps<{ items: (DiscoverItem | Home['spotlight'][number])[] }>()
const ui = useUi()
const auth = useAuth()
const fmt = useFmt()
const { toggleList, playLabel } = useTitleActions()
const discover = useDiscover()
const { t } = useI18n()
const slides = computed(() => props.items.map((s) => {
  if ('card' in s) {
    const c = s.card
    return { ...c, key: c.id, to: `/title/${c.id}`, watch: watchLink(s.target), target: s.target, listed: ui.inList(c), toggle: () => toggleList(c),
      parts: [fmt.kind(c), c.kind === 'series' && c.seasonCount ? t('n.seasons', c.seasonCount) : null, c.year, c.genres.slice(0, 2).join(', '), c.ageRating] }
  }
  return { ...s, key: discoverKey(s), backdrop: s.backdropUrl, to: discover.link(s), watch: s.available ? watchLink({ titleId: s.titleId! }) : null, find: discover.link(s, true), target: null, listed: discover.inList(s), toggle: () => discover.toggle(s), peek: s,
    parts: [fmt.kind(s), s.year, s.genres.slice(0, 2).join(', ')] }
}))
const i = ref(0)
const c = computed(() => slides.value[Math.min(i.value, slides.value.length - 1)]!)
const peek = () => { if (!('peek' in c.value) || !c.value.peek) return; ui.peek = c.value.peek; seen(about(c.value.peek), 'opened') }
const about = (d: DiscoverItem) => ({ ...tasteTarget(d, discover.idOf(d)), shelf: 'spotlight', place: i.value })

// Листается сама, пока её не трогают и на неё смотрят. Выбрали кадр сами — остаётся на нём
const el = useTemplateRef<HTMLElement>('el')
const over = useElementHover(el)
const { focused } = useFocusWithin(el)
const visible = useElementVisibility(el)
const page = useDocumentVisibility()
const calm = useCalm()
const broken = reactive(new Set<string>())
const picked = ref(false)
const pick = (n: number) => { picked.value = true; i.value = (n + slides.value.length) % slides.value.length }
const rolling = computed(() => slides.value.length > 1 && !picked.value && !over.value && !focused.value && visible.value && page.value === 'visible' && !calm.value && !ui.menu)
watch([rolling, i], (_, __, clean) => {
  if (!rolling.value) return
  const next = (i.value + 1) % slides.value.length
  // Следующий кадр готовим заранее, иначе смена мигнёт чёрным
  const src = imgUrl(slides.value[next]!.backdrop, 1920)
  if (src) { const img = new Image(); img.referrerPolicy = 'no-referrer'; img.sizes = WIDE; img.srcset = imgWide(slides.value[next]!.backdrop) ?? ''; img.src = src }
  const id = setTimeout(() => { i.value = next }, 9000)
  clean(() => clearTimeout(id))
}, { immediate: true })
watch([c, visible], (_, __, clean) => {
  const d = 'peek' in c.value ? c.value.peek : null
  if (!d || !visible.value || page.value !== 'visible') return
  const id = setTimeout(() => seen(about(d), 'shown'), 1000)
  clean(() => clearTimeout(id))
}, { immediate: true })
useSwipe(el, { threshold: 60, onSwipeEnd: (_, dir) => { if (slides.value.length > 1 && (dir === 'left' || dir === 'right')) pick(i.value + (dir === 'left' ? 1 : -1)) } })
</script>

<template>
  <section ref="el" class="spot" :aria-label="$t('home.spotlight')">
    <Transition name="spot"><FadeImg v-if="c.backdrop" :key="c.key" class="spot__img" :srcset="imgWide(c.backdrop)" :sizes="WIDE" :src="imgUrl(c.backdrop, 1920)" fetchpriority="high" /></Transition>
    <div class="spot__scrim" aria-hidden="true" />
    <div class="spot__body">
      <p class="eyebrow"><Dots :parts="c.parts" :rating="c.rating" /></p>
      <h1 v-if="'logo' in c && c.logo && !broken.has(c.logo)" class="hero__logo"><NuxtLink :to="c.to" @click="peek"><img :src="imgUrl(c.logo, 780)" :alt="c.title" @error="broken.add(c.logo)"></NuxtLink></h1>
      <h1 v-else class="display" :class="headingSize(c.title)"><NuxtLink :to="c.to" @click="peek">{{ c.title }}</NuxtLink></h1>
      <p v-if="c.reason || c.overview" class="spot__reason">{{ c.reason ?? c.overview }}</p>
      <div class="actions">
        <NuxtLink v-if="c.watch" class="btn btn--play" :to="c.watch"><Ic n="ph:play-fill" /><span>{{ playLabel(c.target) }}</span></NuxtLink>
        <NuxtLink v-else-if="auth.canFind && 'find' in c" class="btn btn--play" :to="c.find" @click="peek"><Ic n="ph:magnifying-glass" /><span>{{ $t('title.find') }}</span></NuxtLink>
        <NuxtLink class="btn" :class="c.watch || auth.canFind ? 'btn--ghost' : 'btn--play'" :to="c.to" @click="peek"><Ic n="ph:info" /><span>{{ $t('act.info') }}</span></NuxtLink>
        <button class="round-btn" :class="{ 'is-on': c.listed }" type="button" :disabled="discover.busy.value" :aria-pressed="c.listed" :aria-label="$t(c.listed ? 'act.listRemove' : 'act.listAdd')" @click="c.toggle()"><Ic :n="discover.busy.value ? 'ph:circle-notch' : c.listed ? 'ph:check' : 'ph:plus'" :class="{ spin: discover.busy.value }" /></button>
      </div>
      <div v-if="c.target?.state === 'resume' && c.target.durationMs" class="spot__resume"><ProgressLine :value="c.target.positionMs / c.target.durationMs" /><span><Dots :parts="[c.target.episode != null ? fmt.seasonEp(c.target.season, c.target.episode) : null, fmt.left(c.target)]" /></span></div>
    </div>
    <div v-if="slides.length > 1" class="spot__dots" role="tablist" :aria-label="$t('home.spotlight')">
      <button v-for="(s, n) in slides" :key="s.key" type="button" role="tab" :aria-selected="s === c" :aria-label="s.title" @click="pick(n)" />
    </div>
  </section>
</template>
