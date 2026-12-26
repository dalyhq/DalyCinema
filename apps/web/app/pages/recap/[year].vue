<script setup lang="ts">
import type { Recap } from '~/api/types'
import { api } from '~/api/client'
// Итоги года историями: листаются сами, пальцем, мышью и с клавиатуры
definePageMeta({ layout: 'bare', validate: r => /^\d{4}$/.test(String((r.params as { year: string }).year)) })
const year = Number((useRoute().params as { year: string }).year)
const router = useRouter()
const ui = useUi()
const fmt = useFmt()
const calm = useCalm()
const { t } = useI18n()
const { data, error, reload } = useLoad(sig => api.get<Recap>(`/recap/${year}`, { tz: Intl.DateTimeFormat().resolvedOptions().timeZone }, sig))
useHead({ title: () => data.value?.title ?? '' })
const at = ref(0)
/** Ответы на вопросы; −1 — пропустил и сразу смотрит, что там */
const guessed = reactive<Record<string, number>>({})
const cards = computed(() => data.value?.cards ?? [])
const card = computed(() => cards.value[at.value])
const asking = computed(() => !!card.value?.guess && guessed[card.value.id] === undefined)
const last = computed(() => at.value === cards.value.length - 1)
const held = ref(false)
const visible = useDocumentVisibility()
const rolling = computed(() => !calm.value && !asking.value && !last.value)
const paused = computed(() => held.value || visible.value !== 'visible')

const close = () => (window.history.state?.back ? router.back() : navigateTo('/'))
function next() {
  if (asking.value) guessed[card.value!.id] = -1
  else if (!last.value) at.value++
}
const prev = () => { if (at.value) at.value-- }
// Досмотрел — больше не зовём
watch(last, (l) => { if (l) api.put(`/recap/${year}/seen`).catch(() => {}) })
// Следующий кадр готов до того, как понадобится
watch(card, () => { const art = cards.value[at.value + 1]?.art; if (art) new Image().src = imgUrl(art, 1920)! }, { immediate: true })

const free = (e: Event) => !(e.target as Element).closest('button, a')
let from: { x: number, y: number, t: number } | null = null
const down = (e: PointerEvent) => { if (e.button || !free(e)) return; from = { x: e.clientX, y: e.clientY, t: e.timeStamp }; held.value = true }
function up(e: PointerEvent) {
  held.value = false
  const f = from
  from = null
  if (!f) return
  const [dx, dy] = [e.clientX - f.x, e.clientY - f.y]
  if (dy > 90 && dy > Math.abs(dx)) return close()
  if (Math.abs(dx) > 50) return dx < 0 ? next() : prev()
  // Держали, чтобы дочитать, — это не нажатие
  if (e.timeStamp - f.t < 350) (e.clientX < innerWidth / 3 ? prev : next)()
}
onKeyStroke((e) => {
  if (e.metaKey || e.ctrlKey || e.altKey) return
  if (e.key === 'ArrowRight' || (e.key === ' ' && free(e))) next()
  else if (e.key === 'ArrowLeft') prev()
  else if (e.key === 'Escape') close()
  else return
  e.preventDefault()
})

const busy = ref(false)
async function share() {
  const c = card.value
  if (!c || busy.value) return
  busy.value = true
  try {
    const file = new File([await recapPicture(c)], `dalycinema-${year}.png`, { type: 'image/png' })
    if (matchMedia('(pointer: coarse)').matches && navigator.canShare?.({ files: [file] })) await navigator.share({ files: [file] })
    else {
      const href = URL.createObjectURL(file)
      Object.assign(document.createElement('a'), { href, download: file.name }).click()
      setTimeout(() => URL.revokeObjectURL(href), 10_000)
      ui.toast(t('recap.saved'))
    }
  }
  catch (e) { if ((e as Error).name !== 'AbortError') ui.toast(fmt.error(e)) }
  busy.value = false
}
</script>

<template>
  <div class="rcp" :aria-busy="!data && !error" @pointerdown="down" @pointerup="up" @pointercancel="held = false; from = null">
    <Transition name="rcp-art"><FadeImg v-if="card?.art && !asking" :key="card.art" class="rcp__img" :srcset="imgWide(card.art)" :sizes="WIDE" :src="imgUrl(card.art, 1920)" draggable="false" /></Transition>
    <div class="rcp__scrim" aria-hidden="true" />
    <div v-if="cards.length" class="rcp__bars" :class="{ 'is-paused': paused }" aria-hidden="true"><span v-for="(c, i) in cards" :key="c.id" :class="{ 'is-done': i < at || (i === at && !rolling) }"><i v-if="i === at && rolling" :key="`${at}-${guessed[c.id]}`" @animationend="next" /></span></div>
    <button type="button" class="icon-btn rcp__x" :aria-label="$t('act.close')" @click="close"><Ic n="ph:x" /></button>
    <div v-if="error" class="rcp__none"><StateBlock v-if="(error as { status?: number }).status === 404" :title="$t('recap.none')" :text="$t('recap.noneText')"><NuxtLink class="btn btn--ghost" to="/">{{ $t('recap.home') }}</NuxtLink></StateBlock><ErrorBlock v-else :error="error" @retry="reload" /></div>
    <div v-else-if="card" class="rcp__body" aria-live="polite">
      <RecapStory :key="`${card.id}-${asking}`" :c="card" :guessed="guessed[card.id] ?? null" @guess="guessed[card.id] = $event">
        <div v-if="card.look === 'finale'" class="rs__acts">
          <button type="button" class="btn btn--play" :disabled="busy" @click="share"><Ic :n="busy ? 'ph:circle-notch' : 'ph:share-fat-fill'" :class="{ spin: busy }" /><span>{{ $t('recap.share') }}</span></button>
          <NuxtLink v-if="data?.season" class="btn btn--ghost" to="/explore/season">{{ data.season }}</NuxtLink>
          <button type="button" class="btn btn--text" @click="at = 0"><span>{{ $t('recap.again') }}</span></button>
        </div>
      </RecapStory>
    </div>
    <template v-if="cards.length">
      <button v-if="at" type="button" class="icon-btn rcp__side rcp__side--prev" :aria-label="$t('act.back')" @click="prev"><Ic n="ph:caret-left" /></button>
      <button v-if="!last" type="button" class="icon-btn rcp__side rcp__side--next" :aria-label="$t('act.forward')" @click="next"><Ic n="ph:caret-right" /></button>
    </template>
  </div>
</template>
