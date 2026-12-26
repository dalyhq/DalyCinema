<script setup lang="ts">
import type { DiscoverItem, Onboarding } from '~/api/types'
import { api } from '~/api/client'
// Знакомство: отметить знакомое, чтобы советы были не наугад. Пропустить можно всегда
definePageMeta({ layout: 'bare' })
const { t } = useI18n()
useHead({ title: t('meet.title') })
const auth = useAuth()
const fmt = useFmt()
const { done } = useMeet()
const { data, error, reload } = useLoad(() => api.get<Onboarding>('/onboarding'))
watch(data, (d) => { if (d && !d.items.length) { done(); navigateTo('/', { replace: true }) } })
const said = reactive(new Map<string, 1 | -1>())
const say = (d: DiscoverItem, v: 1 | -1) => { const k = discoverKey(d); if (said.get(k) === v) said.delete(k); else said.set(k, v) }
const of = (v: 1 | -1) => (data.value?.items ?? []).filter(d => said.get(discoverKey(d)) === v).map(d => tasteTarget(d))
const count = computed(() => said.size)
const { busy, act } = useAct()
async function finish(skip = false) {
  const ok = await act(() => api.post('/onboarding', { liked: skip ? [] : of(1), disliked: skip ? [] : of(-1) }))
  // Пропустить дают и тогда, когда сервер не ответил
  if (!ok && !skip) return
  done()
  navigateTo('/', { replace: true })
}
</script>

<template>
  <div class="meet">
    <header class="meet__top"><Logo /><button type="button" class="btn btn--text" :disabled="busy" @click="finish(true)">{{ $t('meet.skip') }}</button></header>
    <div class="meet__head"><h1 class="page__title">{{ $t('meet.title') }}</h1><p class="page__lead">{{ $t('meet.lead', { name: auth.me?.name }) }}</p></div>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <div v-else-if="!data" class="meet__grid" aria-busy="true"><div v-for="n in 12" :key="n" class="sk aspect-[2/3]" /></div>
    <ul v-else class="meet__grid">
      <li v-for="d in data.items" :key="discoverKey(d)" class="meet__one" :class="{ 'is-liked': said.get(discoverKey(d)) === 1, 'is-not': said.get(discoverKey(d)) === -1 }">
        <button type="button" class="meet__pic" tabindex="-1" aria-hidden="true" @click="say(d, 1)"><Art :src="d.posterUrl ?? d.backdropUrl" :w="200" :title="d.title" /></button>
        <span class="meet__name">{{ d.title }}</span><span class="card__sub"><Dots :parts="[fmt.kind(d), d.year]" /></span>
        <span class="meet__acts"><button type="button" :aria-pressed="said.get(discoverKey(d)) === 1" :aria-label="$t('meet.like', { title: d.title })" @click="say(d, 1)"><Ic :n="said.get(discoverKey(d)) === 1 ? 'ph:thumbs-up-fill' : 'ph:thumbs-up'" /></button><button type="button" :aria-pressed="said.get(discoverKey(d)) === -1" :aria-label="$t('meet.not', { title: d.title })" @click="say(d, -1)"><Ic :n="said.get(discoverKey(d)) === -1 ? 'ph:thumbs-down-fill' : 'ph:thumbs-down'" /></button></span>
      </li>
    </ul>
    <footer v-if="data?.items.length" class="meet__foot"><span class="meet__n" role="status">{{ count ? $t('meet.count', { n: count }) : $t('meet.hint') }}</span><button type="button" class="btn btn--play" :disabled="!count || busy" @click="finish()"><Ic v-if="busy" n="ph:circle-notch" class="spin" /><span>{{ $t('meet.done') }}</span></button></footer>
  </div>
</template>
