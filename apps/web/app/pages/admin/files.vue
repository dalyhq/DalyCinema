<script setup lang="ts">
import type { AdminFile, MetadataHit, Page, TitleCard } from '~/api/types'
import { api } from '~/api/client'
const { t } = useI18n()
const fmt = useFmt()
const state = ref<'uncertain' | 'unmatched' | 'matched'>('unmatched')
const q = ref('')
const asked = refDebounced(q, 300)
const items = shallowRef<AdminFile[]>([])
const cursor = ref<string | null>(null)
const { data, error, pending, reload } = useLoad(s => api.get<Page<AdminFile>>('/admin/files', { state: state.value, q: asked.value }, s), [state, asked])
watch(data, (d) => { items.value = d?.items ?? []; cursor.value = d?.nextCursor ?? null })
const { busy, act } = useAct()
const more = () => act(async () => { const p = await api.get<Page<AdminFile>>('/admin/files', { state: state.value, q: asked.value, cursor: cursor.value }); items.value = [...items.value, ...p.items]; cursor.value = p.nextCursor ?? null })
const ICONS = { video: 'ph:film-strip', audio: 'ph:waveform', subtitle: 'ph:subtitles' }

const cur = shallowRef<AdminFile | null>(null)
const open = computed({ get: () => !!cur.value, set: (o) => { if (!o) cur.value = null } })
const where = ref<'mine' | 'meta'>('mine')
const find = ref('')
const findAsked = refDebounced(find, 250)
const season = ref('')
const episode = ref('')
const { data: mine } = useLoad(async s => (cur.value && findAsked.value.trim() ? (await api.get<Page<TitleCard>>('/titles', { q: findAsked.value.trim(), limit: 12 }, s)).items : []), [cur, findAsked])
function edit(f: AdminFile) {
  cur.value = f
  find.value = f.guess.title ?? ''
  season.value = f.guess.season == null ? '' : String(f.guess.season)
  episode.value = f.guess.episode == null ? '' : String(f.guess.episode)
  where.value = 'mine'
}
const num = (v: string) => (v.trim() === '' ? null : Number(v))
const done = (f: AdminFile) => { items.value = items.value.filter(x => x.id !== f.id); cur.value = null }
const match = (to: { titleId: string } | { create: MetadataHit }) => act(async () => { await api.post(`/admin/files/${cur.value!.id}/match`, { ...to, season: num(season.value), episode: num(episode.value) }); done(cur.value!) }, t('admin.matched'))
const ignore = (f: AdminFile) => act(async () => { await api.post(`/admin/files/${f.id}/ignore`); done(f) })
const guess = (f: AdminFile) => [f.titleName ?? f.guess.title, f.guess.year, f.guess.season != null && f.guess.episode != null ? episodeCode(f.guess.season, f.guess.episode) : f.guess.episode, f.guess.studio]
</script>

<template>
  <div>
    <div class="page__head"><h1 class="page__title">{{ $t('admin.files') }}</h1></div>
    <p class="sect__lead">{{ $t('admin.filesNote') }}</p>
    <div class="filters"><div class="seg -ml-3" role="radiogroup"><button v-for="x in (['unmatched', 'uncertain', 'matched'] as const)" :key="x" type="button" role="radio" :aria-checked="state === x" @click="state = x">{{ $t(`admin.fileState.${x}`) }}</button></div><div class="filters__end"><input v-model="q" class="input input--sm w-56!" type="search" :placeholder="$t('admin.fileQuery')" :aria-label="$t('admin.fileQuery')"></div></div>
    <ErrorBlock v-if="error" :error="error" @retry="reload" />
    <StateBlock v-else-if="data && !items.length && !pending" icon="ph:check-circle" :title="$t(state === 'matched' || asked ? 'filter.nothing' : 'admin.allMatched')" :text="state === 'matched' || asked ? undefined : $t('admin.allMatchedText')" />
    <div v-else class="lines"><div v-for="f in items" :key="f.id" class="line line--file"><Ic class="line__ic" :n="ICONS[f.kind]" /><span class="line__main"><span class="line__name">{{ f.path.split('/').at(-1) }}</span><span class="line__meta line__meta--path">{{ f.path.split('/').slice(0, -1).join('/') }}</span><span class="line__meta"><Dots :parts="[...guess(f), fmt.size(f.sizeBytes), fmt.runtime(f.durationMs)]" /></span></span><span class="line__end"><button type="button" class="btn btn--ghost btn--sm h-10!" @click="edit(f)">{{ $t(state === 'matched' ? 'act.edit' : 'admin.match') }}</button><button v-if="state !== 'matched'" type="button" class="icon-btn icon-btn--sm" :title="$t('admin.ignore')" :aria-label="$t('admin.ignore')" :disabled="busy" @click="ignore(f)"><Ic n="ph:eye-slash" /></button></span></div></div>
    <button v-if="cursor" type="button" class="btn btn--ghost mt-5" :disabled="busy" @click="more">{{ $t('act.more') }}</button>
    <Modal v-model:open="open" :title="$t('admin.whatIsIt')">
      <p class="line__meta line__meta--path mb-4">{{ cur?.path }}</p>
      <div class="form__row mb-4"><label class="field"><span class="field__label">{{ $t('title.season') }}</span><input v-model="season" class="input input--sm" inputmode="numeric" placeholder="—"></label><label class="field"><span class="field__label">{{ $t('admin.episode') }}</span><input v-model="episode" class="input input--sm" inputmode="numeric" placeholder="—"></label></div>
      <div class="seg mb-3 -ml-3" role="radiogroup"><button v-for="x in (['mine', 'meta'] as const)" :key="x" type="button" role="radio" :aria-checked="where === x" @click="where = x">{{ $t(`admin.where.${x}`) }}</button></div>
      <template v-if="where === 'mine'"><input v-model="find" class="input mb-3" type="search" :placeholder="$t('admin.f.title')" :aria-label="$t('admin.f.title')"><button v-for="c in mine ?? []" :key="c.id" type="button" class="hit" :disabled="busy" @click="match({ titleId: c.id })"><span class="hit__ph relative overflow-hidden"><Art :src="c.poster" :w="60" title="" /></span><span class="line__main"><span class="line__name">{{ c.title }}</span><span class="line__meta"><Dots :parts="[fmt.kind(c), c.year]" /></span></span><Ic n="ph:caret-right" class="text-fg-4" /></button><p v-if="!mine?.length" class="field__hint py-3">{{ $t('admin.notInLibrary') }}</p></template>
      <MetaSearch v-else :q="find" :year="cur?.guess.year" @pick="match({ create: $event })" />
    </Modal>
  </div>
</template>
