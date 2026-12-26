<script setup lang="ts">
import { api } from '~/api/client'
// Три варианта на вечер вместо бесконечного выбора
const { t } = useI18n()
useHead({ title: t('wtw.title') })
const auth = useAuth()
const tonight = useTonight()
const ask = tonight.ask
const { old } = useOldServer(toRef(tonight, 'error'))
const { data: people } = useLoad(() => api.get<{ id: string, name: string }[]>('/pick/people').catch(() => null))
const TIMES = ['', '30', '60', '90', '120'] as const
const MOODS = ['any', 'light', 'cozy', 'tense', 'sad', 'smart'] as const
const KINDS = ['', 'movie', 'series', 'anime'] as const
const kinds = computed(() => KINDS.filter(k => k !== 'anime' || auth.animeOn))
const kindName = (k: (typeof KINDS)[number]) => t(k === '' ? 'explore.everything' : k === 'movie' ? 'nav.movies' : k === 'series' ? 'nav.series' : 'nav.anime')
const flip = (id: string) => { ask.people = ask.people.includes(id) ? ask.people.filter(x => x !== id) : [...ask.people, id] }

const result = useTemplateRef<HTMLElement>('result')
const calm = useCalm()
async function find(more = false) {
  await tonight.find(more)
  await nextTick()
  // На телефоне ответы ниже вопросов: без прокрутки кажется, что ничего не случилось
  const box = result.value?.getBoundingClientRect()
  if (box && (box.top > innerHeight * 0.6 || box.top < 0)) result.value!.scrollIntoView({ behavior: calm.value ? 'auto' : 'smooth', block: 'start' })
}
</script>

<template>
  <div class="page--plain wtw">
    <div class="page__head"><h1 class="page__title">{{ $t('wtw.title') }}</h1></div>
    <form class="wtw__ask" @submit.prevent="find()">
      <div class="wtw__row"><span id="wtw-time" class="wtw__label">{{ $t('wtw.time') }}</span><div class="chips" role="radiogroup" aria-labelledby="wtw-time"><button v-for="m in TIMES" :key="m" type="button" role="radio" class="chip" :aria-checked="ask.minutes === m" @click="ask.minutes = m">{{ $t(`wtw.min.t${m || 0}`) }}</button></div></div>
      <div class="wtw__row"><span id="wtw-mood" class="wtw__label">{{ $t('wtw.mood') }}</span><div class="chips" role="radiogroup" aria-labelledby="wtw-mood"><button v-for="m in MOODS" :key="m" type="button" role="radio" class="chip" :aria-checked="ask.mood === m" @click="ask.mood = m">{{ $t(`wtw.moods.${m}`) }}</button></div></div>
      <div class="wtw__row"><span id="wtw-kind" class="wtw__label">{{ $t('wtw.kind') }}</span><div class="chips" role="radiogroup" aria-labelledby="wtw-kind"><button v-for="k in kinds" :key="k" type="button" role="radio" class="chip" :aria-checked="ask.kind === k" @click="ask.kind = k">{{ kindName(k) }}</button></div></div>
      <div v-if="people" class="wtw__row"><span id="wtw-with" class="wtw__label">{{ $t('wtw.with') }}</span>
        <div v-if="people.length" class="chips" role="group" aria-labelledby="wtw-with"><button type="button" class="chip" :aria-pressed="!ask.people.length" @click="ask.people = []">{{ $t('wtw.alone') }}</button><button v-for="p in people" :key="p.id" type="button" class="chip" :aria-pressed="ask.people.includes(p.id)" @click="flip(p.id)">{{ p.name }}</button></div>
        <p v-else class="field__hint wtw__hint">{{ $t('wtw.nobody') }} <NuxtLink class="link" to="/settings/taste#set-companions">{{ $t('settings.part.taste') }}</NuxtLink></p></div>
      <div class="wtw__row"><label for="wtw-text" class="wtw__label">{{ $t('wtw.text') }}</label><input id="wtw-text" v-model="ask.text" class="input" type="text" maxlength="200" :placeholder="$t('wtw.textHint')" autocomplete="off" enterkeyhint="search"></div>
      <div class="wtw__row"><span class="wtw__label">{{ $t('wtw.now') }}</span><Toggle v-model="ask.available" :label="$t('wtw.now')" /></div>
      <button class="btn wtw__go" :class="tonight.items?.length ? 'btn--ghost' : 'btn--play'" type="submit" :disabled="tonight.busy"><Ic v-if="tonight.busy" n="ph:circle-notch" class="spin" /><span>{{ $t('wtw.go') }}</span></button>
    </form>

    <section ref="result" class="wtw__result" :aria-label="$t('wtw.result')" :aria-busy="tonight.busy">
      <StateBlock v-if="old" :title="$t('wtw.old')" />
      <ErrorBlock v-else-if="tonight.error" :error="tonight.error" @retry="find()" />
      <div v-else-if="tonight.busy" class="wtw__cards"><div v-for="n in 3" :key="n"><div class="sk aspect-video" /><div class="sk mt-4 h-5 w-2/3" /><div class="sk mt-3 h-4 w-1/2" /></div></div>
      <template v-else-if="tonight.items">
        <template v-if="tonight.items.length">
          <div class="wtw__cards" role="list"><PickCard v-for="(d, i) in tonight.items" :key="discoverKey(d)" :d="d" :place="i" /></div>
          <button type="button" class="btn btn--ghost mt-8" @click="find(true)"><Ic n="ph:arrows-clockwise" /><span>{{ $t('wtw.more') }}</span></button>
        </template>
        <StateBlock v-else icon="ph:film-slate" :title="$t(tonight.again ? 'wtw.end' : 'wtw.none')" :text="$t(tonight.again ? 'wtw.endText' : ask.available && auth.canFind ? 'wtw.noneNow' : 'wtw.noneText')"><button v-if="tonight.again" type="button" class="btn btn--ghost" @click="find()"><span>{{ $t('wtw.restart') }}</span></button><button v-else-if="ask.available" type="button" class="btn btn--ghost" @click="ask.available = false; find()"><span>{{ $t('wtw.wider') }}</span></button></StateBlock>
      </template>
    </section>
  </div>
</template>
