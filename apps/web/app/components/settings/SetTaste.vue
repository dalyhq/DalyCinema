<script setup lang="ts">
import type { TasteProfile } from '~/api/types'
import { api } from '~/api/client'
// «Мой вкус»: что сервер понял о человеке. Лишнее можно выключить, всё сразу — забыть
const { t } = useI18n()

const { data, error, reload } = useLoad(() => api.get<TasteProfile>('/taste'))
const { old } = useOldServer(error)
const { link } = useDiscover()
const { bind } = useSettings()
const companions = bind('companions')
const { busy, act } = useAct()

const KINDS = ['genre', 'theme', 'mood', 'country', 'studio'] as const
const groups = computed(() => KINDS.map((kind) => {
  const rows = (data.value?.facets ?? []).filter(f => f.kind === kind).sort((a, b) => b.share - a.share)
  return { kind, rows, max: Math.max(0.01, ...rows.map(f => f.share)) }
}).filter(g => g.rows.length))
const open = reactive(new Set<string>())
const FEW = 6
const pct = (x: number) => (x > 0 && x < 0.01 ? t('taste.under') : t('taste.pct', { n: Math.round(x * 100) }))
/** Видно сразу; ответ сервера — весь вкус заново */
async function mute(f: TasteProfile['facets'][number], muted: boolean) {
  const was = data.value
  data.value = { ...data.value!, facets: data.value!.facets.map(x => (x.key === f.key ? { ...x, muted } : x)) }
  if (!await act(async () => { data.value = await api.patch<TasteProfile>(`/taste/facets/${encodeURIComponent(f.key)}`, { muted }) })) data.value = was
}
const decades = computed(() => (data.value?.decades ?? []).slice().sort((a, b) => a.decade - b.decade).map(d => ({ key: String(d.decade), name: t('filter.decade', { d: d.decade }), tick: t('filter.decade', { d: d.decade }), value: d.share * 100, text: pct(d.share) })))
const asking = ref(false)
const reset = async () => { if (await act(async () => { await api.del('/taste'); await reload() }, t('taste.resetDone'))) asking.value = false }
</script>

<template>
  <StateBlock v-if="old" icon="ph:thumbs-up" :title="$t('taste.old')" />
  <ErrorBlock v-else-if="error && !data" :error="error" @retry="reload" />
  <div v-else-if="!data" class="grid gap-2" aria-busy="true"><div v-for="n in 6" :key="n" class="sk h-14" /></div>
  <template v-else>
    <StateBlock v-if="!data.signals || !data.facets.length" icon="ph:thumbs-up" :title="$t('taste.empty')" :text="$t('taste.emptyText')"><NuxtLink class="btn btn--ghost" to="/welcome">{{ $t('taste.meet') }}</NuxtLink></StateBlock>
    <template v-else>
      <section class="sect"><ul v-if="data.notes.length" class="taste__notes"><li v-for="n in data.notes" :key="n">{{ n }}</li></ul><p class="field__hint"><Dots :parts="[$t('taste.signals', data.signals), data.network === 'on' && $t('taste.network')]" /></p></section>
      <section id="set-facets" class="sect"><h2 class="sect__title">{{ $t('taste.facets') }}</h2><p class="sect__lead">{{ $t('taste.facetsNote') }}</p>
        <div v-for="g in groups" :key="g.kind" class="taste__group"><h3 class="taste__kind">{{ $t(`taste.kind.${g.kind}`) }}</h3>
          <ul class="lines">
            <li v-for="f in open.has(g.kind) ? g.rows : g.rows.slice(0, FEW)" :key="f.key" class="line facet" :class="{ 'is-muted': f.muted }">
              <span class="facet__main"><span class="facet__top"><span class="facet__name">{{ f.name }}</span><span class="facet__share">{{ f.muted ? $t('taste.muted') : pct(f.share) }}</span></span><span class="hbar__t" aria-hidden="true"><i :style="{ width: `${(f.share / g.max) * 100}%` }" /></span></span>
              <span class="facet__pics"><NuxtLink v-for="d in f.examples.slice(0, 4)" :key="discoverKey(d)" class="facet__pic" :to="link(d)" :aria-label="d.title" :title="d.title"><Art :src="d.posterUrl ?? d.backdropUrl" :w="60" title="" /></NuxtLink></span>
              <Toggle :model-value="!f.muted" :label="$t('taste.use', { name: f.name })" @update:model-value="mute(f, !$event)" />
            </li>
          </ul>
          <button v-if="g.rows.length > FEW" type="button" class="btn btn--text -ml-2.5" :aria-expanded="open.has(g.kind)" @click="open.has(g.kind) ? open.delete(g.kind) : open.add(g.kind)">{{ $t(open.has(g.kind) ? 'act.collapse' : 'taste.all', { n: g.rows.length }) }}</button>
        </div></section>
      <section v-if="data.people.length" id="set-people" class="sect"><h2 class="sect__title mb-3">{{ $t('taste.people') }}</h2><ul class="lines taste__people"><li v-for="p in data.people" :key="p.name + p.role"><NuxtLink class="line line--btn" :to="{ path: '/search', query: { q: p.name } }"><span class="line__main"><span class="line__name">{{ p.name }}</span><span class="line__meta">{{ p.role }}</span></span><span class="line__meta flex-none">{{ $t('n.titles', p.count) }}</span></NuxtLink></li></ul></section>
      <section v-if="decades.length > 1" class="sect"><h2 class="sect__title mb-6">{{ $t('taste.decades') }}</h2><BarChart :label="$t('taste.decades')" :points="decades" :height="96" /></section>
    </template>
    <section class="sect"><h2 class="sect__title">{{ $t('taste.together') }}</h2>
      <SetRow id="companions" :name="$t('taste.companions')" :note="$t('taste.companionsNote')"><Toggle :model-value="!!companions" :label="$t('taste.companions')" @update:model-value="companions = $event" /></SetRow></section>
    <section v-if="data.signals" id="set-reset" class="sect"><h2 class="sect__title">{{ $t('taste.reset') }}</h2><p class="sect__lead">{{ $t('taste.resetNote') }}</p><button type="button" class="btn btn--danger" @click="asking = true">{{ $t('taste.reset') }}</button></section>
    <Confirm v-model:open="asking" :title="$t('taste.resetQ')" :text="$t('taste.resetText')" :action="$t('taste.resetDo')" :busy="busy" @confirm="reset" />
  </template>
</template>
