<script setup lang="ts">
import type { Download, DownloadRequest, Episode, ManualReleases, PlayTarget, TitleDetail, TitleRelease, TitleReleases } from '~/api/types'
import { ApiFailure, api } from '~/api/client'
// Раздачи тайтла: смотреть сразу или скачать. Живёт внутри окна: закрыли — перестали ждать
const props = defineProps<{ title: TitleDetail, season: number | null, episode?: number | null, /** ручной поиск, только админ */ byHand?: boolean }>()
const emit = defineEmits<{ added: [], close: [] }>()
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()

const season = ref(props.season)
const episode = ref(props.episode ?? null)
const pickSeason = (n: number) => { season.value = n; episode.value = null }
const { hidden } = useSpoilers()
const { data: episodes } = useLoad(async s => (season.value == null ? null : await api.get<Episode[]>(`/titles/${props.title.id}/episodes`, { season: season.value }, s)), [season])
const pickedEpisode = computed({ get: () => (episode.value == null ? '' : String(episode.value)), set: (v) => { episode.value = v ? Number(v) : null } })
const episodeList = computed(() => [{ value: '', label: t('release.season') }, ...(episodes.value ?? []).filter(e => e.season === season.value && (e.available || e.number === episode.value || !e.airDate || Date.parse(e.airDate) <= Date.now())).map(e => ({ value: String(e.number), label: e.title && !hidden(e) ? `${e.number}. ${e.title}` : t('fmt.episode', { n: e.number }) }))])
// ─── Ручной поиск: свой запрос и то, что сервер отбросил ───
const manual = ref(!!props.byHand && auth.isAdmin)
const q = ref('')
const asked = ref('')
type Row = TitleRelease
const part = () => ({ season: season.value, episode: episode.value })
const { data, error: handError, pending: handPending, reload: handReload } = useLoad(async s => (manual.value ? await api.get<ManualReleases>(`/admin/titles/${props.title.id}/releases`, { q: asked.value, ...part() }, s) : null), [season, episode, manual, asked])

// ─── Обычный поиск: строки появляются, как только источник ответил ───
/** Старый сервер называет только число источников и тех, кто не ответил */
const known = ref<number | null>(null)
const { rows: found, sources, busy, error: liveError, order, best, reload: liveReload } = useStream<TitleRelease>(() => (manual.value ? null : { path: `/titles/${props.title.id}/releases/live`, query: part() }), [season, episode, manual], {
  key: r => r.id,
  old: async (s) => {
    const all = await api.get<TitleReleases>(`/titles/${props.title.id}/releases`, part(), s)
    known.value = all.indexers
    return { items: all.items, sources: all.failed.map((f, i) => ({ id: `f${i}`, name: f.indexer, state: 'failed', count: 0, tookMs: 0, error: f.error })) }
  },
})
// ─── Осмотр: лучшие из найденных сервер открывает и уточняет строки. Старое расставленное ждёт, пока человек не отойдёт ───
const { progress, next, stop: stopLook } = useLook(found, () => (manual.value || busy.value || !found.value.length ? null : { path: `/titles/${props.title.id}/releases/look`, query: part() }), [busy])
watch(manual, stopLook)
/** Список переставлен с учётом осмотра: негодное уходит к отброшенным, а до того стоит на своём месте с причиной */
const settled = ref(false)
function settle() {
  if (next.value) { order.value = next.value.order; best.value = next.value.best; next.value = null; settled.value = true }
}
watch(next, () => { if (!touched.value) settle() })
const icons = computed(() => new Map(sources.value.map(s => [s.name, s.icon])))
const pending = computed(() => (manual.value ? handPending.value : busy.value && !found.value.length))
const error = computed(() => (manual.value ? handError.value : liveError.value))
const reload = () => (manual.value ? handReload() : liveReload())
const asks = computed(() => (manual.value ? data.value?.indexers ?? 0 : known.value ?? sources.value.length))
const silent = computed(() => (manual.value ? data.value?.failed.length ?? 0 : sources.value.filter(isSilent).length))

// Лучшая известна, когда ответили все. Если человек уже ведёт по списку, ничего не двигаем и не помечаем, а предлагаем
const box = useTemplateRef<HTMLElement>('box')
const touched = ref(false)
const ranked = ref(false)
watch(busy, (on) => {
  if (on) { touched.value = false; ranked.value = false; settled.value = false }
  else if (!touched.value) ranked.value = true
})
// Пока человек не взялся за список, хорошее встаёт наверх сразу; взялся — новое ложится в конец
const held = ref<string[] | null>(null)
watch(touched, (on) => { held.value = on ? live.value.map(r => r.id) : null })
const live = computed(() => (held.value ? rankRows(found.value, held.value, r => r.id) : sortReleases(found.value, 'best')))
// Мышь ушла со списка — двигать снова можно. Палец «уходит» после каждого касания, ему не верим
function letGo(e: PointerEvent) {
  if (e.pointerType !== 'mouse' || box.value?.contains(document.activeElement) || active.value) return
  touched.value = false
  if (!busy.value) { ranked.value = true; settle() }
}
const top = computed(() => (busy.value ? null : best.value ?? found.value.find(r => r.recommended)?.id ?? null))
const sorted = computed(() => rankRows(found.value, order.value.length ? order.value : top.value ? [top.value] : [], r => r.id))
const canRank = computed(() => !manual.value && !busy.value && !!next.value || !manual.value && !busy.value && !ranked.value && (!!top.value || sorted.value.some((r, i) => r.id !== live.value[i]?.id)))
async function rank() {
  ranked.value = true
  settle()
  await nextTick()
  box.value?.querySelector('.rel')?.scrollIntoView({ block: 'nearest' })
}
const rows = computed((): Row[] => (manual.value ? data.value?.items ?? [] : (ranked.value ? sorted.value : live.value).map(r => ({ ...r, recommended: ranked.value && r.id === top.value && !r.rejected }))))
const bad = (r: Row) => !!r.rejected && (manual.value || settled.value)
const all = computed(() => rows.value.filter(r => !bad(r)))
// ─── Фильтры: выбранное качество помнится, пока открыт сайт ───
const quality = useState<Quality | ''>('release-quality', () => '')
const voice = ref('')
const sort = ref<ReleaseSort>('best')
const fits = (r: Row, q: string, v: string) => (!q || qualityOf(r) === q) && (!v || voicesOf(r).includes(v))
const good = computed(() => { const some = all.value.filter(r => fits(r, quality.value, voice.value)); return sort.value === 'best' ? some : sortReleases(some, sort.value) })
const qualities = computed(() => { const n = tally(all.value.filter(r => fits(r, '', voice.value)).map(qualityOf)); return QUALITIES.filter(q => n.has(q) || q === quality.value).map(q => ({ value: q, label: q === '?' ? t('release.noQuality') : q, count: n.get(q) ?? 0 })) })
const voiceName = (v: string) => (v === 'original' ? t('release.original') : v.startsWith('k:') ? t(`dub.${v.slice(2)}`) : v.slice(2))
const voices = computed(() => {
  const n = tally(all.value.filter(r => fits(r, quality.value, '')).flatMap(voicesOf))
  if (voice.value && !n.has(voice.value)) n.set(voice.value, 0)
  const rank = (v: string) => (v.startsWith('k:') ? 0 : v === 'original' ? 1 : 2)
  return [{ value: '', label: t('release.anyVoice') }, ...[...n].sort((a, b) => rank(a[0]) - rank(b[0]) || b[1] - a[1]).map(([value, count]) => ({ value, label: voiceName(value), count }))]
})
const sorts = computed(() => (['best', 'seeders', 'size'] as const).map(value => ({ value, label: t(`release.${value === 'best' ? 'byBest' : value === 'seeders' ? 'bySeeders' : 'bySize'}`) })))
const filters = computed(() => all.value.length > 3 || !!quality.value || !!voice.value)
const reset = () => { quality.value = ''; voice.value = '' }
const refused = computed(() => rows.value.filter(bad))
/** Что внутри и полное имя: раскрыта одна раздача */
const opened = ref<string | null>(null)
const showRefused = ref(false)
const list = computed(() => (showRefused.value ? [...good.value, ...refused.value] : good.value))
const queries = computed(() => data.value?.queries ?? [])
const look = () => { const x = q.value.trim(); if (x === asked.value) reload(); else asked.value = x }
const failed = computed(() => (manual.value ? data.value?.failed.map(f => ({ name: f.indexer, error: f.error })) ?? [] : sources.value.filter(isSilent)).map(f => (auth.isAdmin && f.error ? `${f.name} (${f.error})` : f.name)).join(', '))

const langs = (r: TitleRelease) => fmt.langList(r.langs)
/** «Дубляж, LostFilm»; не сказано ничего — языки */
const spoken = (r: TitleRelease) => [r.voice && t(`dub.${r.voice}`), r.studios.join(', ')].filter(Boolean).join(', ') || langs(r) || (r.original ? t('release.original') : null)
const extras = (r: TitleRelease) => [(r.voice || r.studios.length > 0) && langs(r), r.original && (r.voice || r.studios.length > 0 || r.langs.length > 0) && t('release.withOriginal'), !!r.subs?.length && t('release.subs', { list: fmt.lower(fmt.langList(r.subs)) })]
function parts(r: TitleRelease) {
  if (props.title.kind === 'movie') return null
  const { episodes: e, seasons: s } = r
  // Не с первой серии: счёт об этом промолчал бы
  const count = e && (s.length > 1 && e.from > 1 ? fmt.lower(t('release.episodes', { from: e.from, to: e.to })) : t('n.episodes', e.to - e.from + 1))
  if (s.length > 1) return [t('release.seasons', { from: Math.min(...s), to: Math.max(...s) }), count].filter(Boolean).join(', ')
  if (e?.from === e?.to && e) return t('fmt.episode', { n: e.from })
  const whole = props.title.seasons.find(x => x.number === s[0])?.episodeCount
  if (e && !(e.from === 1 && whole && e.to >= whole)) return t('release.episodes', { from: e.from, to: e.to })
  return [t('release.season'), count].filter(Boolean).join(', ')
}

const active = ref<{ id: string, keep: boolean } | null>(null)
const problem = ref<{ id: string, text: string } | null>(null)
let gone = false
onScopeDispose(() => { gone = true })

/** Что включить: выбранную серию, иначе ту, на которой человек остановился, иначе первую непросмотренную из раздачи */
async function playable(r: TitleRelease): Promise<Pick<PlayTarget, 'titleId' | 'episodeId'> | null> {
  const { target } = await api.get<TitleDetail>(`/titles/${props.title.id}`)
  if (season.value == null) return target ?? null
  const list = (await api.get<Episode[]>(`/titles/${props.title.id}/episodes`, { season: season.value })).filter(e => e.available && (episode.value != null ? e.number === episode.value : !r.episodes || (e.number >= r.episodes.from && e.number <= r.episodes.to)))
  const e = list.find(x => x.id === target?.episodeId) ?? list.find(x => !x.watched) ?? list[0]
  return e ? { titleId: props.title.id, episodeId: e.id } : null
}
async function wait(d: Download, r: TitleRelease) {
  let opened = 0
  for (const until = Date.now() + 90_000; !gone && Date.now() < until; await new Promise(ok => setTimeout(ok, 1500))) {
    const [found, all] = await Promise.all([playable(r).catch(() => null), api.get<Download[]>('/downloads').catch(() => [])])
    if (found) return found
    const own = all.find(x => x.id === d.id)
    if (own?.state === 'error') throw new ApiFailure(-1, 'download', own.error ?? '')
    // Состав раздачи уже известен, а нужной серии всё нет
    if (own?.files.length && episode.value != null) {
      opened ||= Date.now()
      if (Date.now() - opened > 20_000) throw new ApiFailure(-1, 'episode', t('release.noEpisode', { n: episode.value }))
    }
  }
  return null
}
async function take(r: TitleRelease, keep: boolean) {
  // Выбор сделан: скорость нужнее просмотру
  stopLook()
  active.value = { id: r.id, keep }
  problem.value = null
  try {
    const body: DownloadRequest = { source: r.source, keep, titleId: props.title.id, season: season.value ?? undefined, episode: episode.value ?? undefined }
    const d = await api.post<Download>('/downloads', body)
    emit('added')
    if (keep) {
      emit('close')
      ui.toast(t('release.started', { title: props.title.title }), { long: true, action: t('nav.downloads'), onAction: () => navigateTo('/downloads') })
      return
    }
    const to = await wait(d, r)
    if (gone) return
    if (to) { const link = watchLink(to); return await navigateTo({ ...link, query: { ...link.query, r: d.id } }) }
    problem.value = { id: r.id, text: t('release.slow') }
  }
  catch (e) { problem.value = { id: r.id, text: fmt.error(e) } }
  active.value = null
}
</script>

<template>
  <div v-if="title.seasons.length > 1 || episodeList.length > 2 || episode != null" class="flex flex-wrap items-center gap-2 mb-2">
    <Pick v-if="title.seasons.length > 5" :model-value="String(season)" :label="$t('title.season')" :options="title.seasons.map(s => ({ value: String(s.number), label: fmt.seasonName(s.number, s.name) }))" @update:model-value="pickSeason(Number($event))" />
    <div v-else-if="title.seasons.length > 1" class="seg -ml-3 scroll-x" role="radiogroup" :aria-label="$t('title.season')"><button v-for="s in title.seasons" :key="s.id" type="button" role="radio" class="flex-none" :aria-checked="season === s.number" @click="pickSeason(s.number)">{{ fmt.seasonName(s.number, s.name) }}</button></div>
    <Pick v-if="episodeList.length > 1" v-model="pickedEpisode" :label="$t('release.episode')" :options="episodeList" neutral="" />
  </div>
  <form v-if="manual" class="flex gap-2 mb-2" @submit.prevent="look"><input v-model="q" class="input input--sm min-w-0 flex-1" type="search" :placeholder="queries[0] ?? $t('manual.query')" :aria-label="$t('manual.query')"><button class="btn btn--ghost h-10! flex-none" :disabled="pending"><Ic n="ph:magnifying-glass" /><span>{{ $t('dl.search') }}</span></button></form>
  <SourceLine v-if="!manual && !error && (busy || asks) && (pending || rows.length)" ability="indexer" :sources="sources" :busy="busy" :found="rows.length" :look="progress" @retry="reload"><button v-if="canRank" type="button" class="btn btn--text text-amber!" @click="rank">{{ $t('stream.rank') }}</button></SourceLine>
  <div v-if="pending" aria-busy="true">
    <p v-if="manual" class="field__hint flex items-center gap-2 py-3" role="status"><Ic n="ph:circle-notch" class="spin" />{{ $t('release.searching') }}</p>
    <div v-for="n in 4" :key="n" class="rel"><span class="line__main gap-2!"><span class="sk h-4 w-2/5" /><span class="sk h-3 w-3/5" /></span></div>
  </div>
  <ErrorBlock v-else-if="error" class="py-6!" :error="error" @retry="reload" />
  <template v-else>
    <StateBlock v-if="!asks" class="py-6!" :title="$t('release.noSources')" :text="$t(auth.isAdmin ? 'release.noSourcesAdmin' : 'release.noSourcesText')"><NuxtLink v-if="auth.isAdmin" class="btn btn--play" to="/admin/sources">{{ $t('release.setup') }}</NuxtLink></StateBlock>
    <StateBlock v-else-if="!rows.length" class="py-6!" :title="$t(silent >= asks ? 'release.silent' : 'release.nothing')" :text="silent ? $t('release.failed', { names: failed }) : $t(title.kind === 'series' ? 'release.nothingSeries' : 'release.nothingText')"><button type="button" class="btn btn--ghost" @click="reload"><Ic n="ph:arrow-clockwise" /><span>{{ $t('act.retry') }}</span></button></StateBlock>
    <template v-else>
      <div v-if="filters" class="rel__filters">
        <div v-if="qualities.length > 1" class="chips scroll-x" role="radiogroup" :aria-label="$t('release.quality')">
          <button type="button" role="radio" class="chip" :aria-checked="!quality" @click="quality = ''">{{ $t('release.all') }}</button>
          <button v-for="x in qualities" :key="x.value" type="button" role="radio" class="chip" :aria-checked="quality === x.value" @click="quality = x.value">{{ x.label }}<span class="chip__n">{{ x.count }}</span></button>
        </div>
        <div class="rel__picks">
          <Pick v-if="voices.length > 2" v-model="voice" :label="$t('release.voice')" :options="voices" neutral="" />
          <Pick v-model="sort" :label="$t('release.sort')" :options="sorts" neutral="best" />
        </div>
      </div>
      <div ref="box" @pointermove="touched = true" @pointerdown="touched = true" @focusin="touched = true" @pointerleave="letGo">
      <p v-if="all.length && !good.length" class="field__hint py-3">{{ $t('release.noMatch') }} <button type="button" class="btn btn--text" @click="reset">{{ $t('release.reset') }}</button></p>
      <p v-if="manual && !all.length" class="field__hint py-3">{{ $t('manual.noGood') }}</p>
      <div v-for="r in list" :key="r.id" class="rel" :class="{ 'rel--best': r.recommended }">
        <span class="line__main">
          <span v-if="r.recommended" class="rel__best">{{ $t('release.best') }}</span>
          <span class="rel__name"><Dots :parts="[...(pictureOf(r).length ? pictureOf(r) : [$t('release.unknown')]), spoken(r)]" /></span>
          <span class="line__meta"><Dots :parts="[!r.rejected && parts(r), ...extras(r), fmt.size(r.sizeBytes), r.seeders != null && $t('n.seeders', r.seeders)]" /></span>
          <button type="button" class="rel__from" :aria-expanded="opened === r.id" :title="$t('release.inside')" @click="opened = opened === r.id ? null : r.id"><PluginIcon :icon="icons.get(r.indexer) ?? null" ability="indexer" :size="20" /><span><Dots :parts="[r.indexer, r.inside?.state === 'checked' && $t('release.checked'), r.inside?.state === 'silent' && $t('release.nobody')]" /></span><Ic :n="opened === r.id ? 'ph:caret-up' : 'ph:caret-down'" /></button>
          <InsideList v-if="opened === r.id && r.inside?.state === 'checked'" :x="r.inside" />
          <span v-if="manual || opened === r.id" class="rel__raw" :class="{ 'is-whole': opened === r.id }" :title="r.title">{{ r.title }}</span>
          <span v-if="r.rejected" class="rel__why"><Ic n="ph:prohibit" />{{ r.rejected }}</span>
          <span v-if="active?.id === r.id && !active.keep" class="line__meta text-fg-2!" role="status">{{ $t('release.opening') }}</span>
          <span v-if="problem?.id === r.id" class="err" role="alert">{{ problem.text }}</span>
        </span>
        <span class="rel__acts">
          <button type="button" class="btn btn--sm" :class="r.recommended ? 'btn--play' : 'btn--ghost'" :disabled="!!active" :aria-label="$t('act.watchTitle', { title: r.title })" @click="take(r, false)"><Ic :n="active?.id === r.id && !active.keep ? 'ph:circle-notch' : 'ph:play-fill'" :class="{ spin: active?.id === r.id && !active.keep }" /><span>{{ episode != null ? $t('release.watchEp', { n: episode }) : $t('act.watch') }}</span></button>
          <button v-if="auth.canDownload" type="button" class="btn btn--text" :disabled="!!active" :aria-label="$t('release.saveTitle', { title: r.title })" @click="take(r, true)"><Ic :n="active?.id === r.id && active.keep ? 'ph:circle-notch' : 'ph:download-simple'" :class="{ spin: active?.id === r.id && active.keep }" /><span>{{ $t('release.save') }}</span></button>
        </span>
      </div>
      <button v-if="refused.length" type="button" class="btn btn--text -ml-2.5" :aria-expanded="showRefused" @click="showRefused = !showRefused">{{ $t(showRefused ? 'manual.hide' : 'manual.show', { n: refused.length }) }}<Ic :n="showRefused ? 'ph:caret-up' : 'ph:caret-down'" /></button>
      <p v-if="manual && failed" class="field__hint mt-4">{{ $t('release.failed', { names: failed }) }} <button type="button" class="btn btn--text" :disabled="!!active" @click="reload">{{ $t('act.retry') }}</button></p>
      <p class="field__hint mt-4">{{ $t(auth.canDownload ? 'release.note' : 'release.noteWatch') }}</p>
      </div>
    </template>
    <p v-if="queries.length" class="field__hint mt-4">{{ $t('manual.asked', { list: queries.map(x => `«${x}»`).join(', ') }) }}</p>
    <button v-if="auth.isAdmin && !manual && asks" type="button" class="btn btn--text -ml-2.5 mt-2" @click="manual = true"><Ic n="ph:list-magnifying-glass" />{{ $t('manual.open') }}</button>
  </template>
</template>
