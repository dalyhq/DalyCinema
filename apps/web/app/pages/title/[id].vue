<script setup lang="ts">
import type { AnimeInfo, Episode, Room, Selection, TitleCard, TitleDetail, TitleFriend, Trailer, UpscaleScope } from '~/api/types'
import { api } from '~/api/client'
const route = useRoute()
const id = route.params.id as string
const Link = resolveComponent('NuxtLink')
const { t } = useI18n()
const fmt = useFmt()
const ui = useUi()
const auth = useAuth()
const { toggleList, setWatched, playLabel } = useTitleActions()
const { statusMenu } = useMarks()

const { data, error, reload } = useLoad(() => api.get<TitleDetail>(`/titles/${id}`))
useHead({ title: () => data.value?.title ?? '' })
useEventBus<string>('title').on((x) => { if (x === id) reload() })
const selection = ref<Selection>({})
const prefsOpen = ref(false)
const season = ref<number | null>(null)
watch(data, (d) => {
  if (!d) return
  selection.value = d.selection
  season.value ??= d.target?.season ?? d.seasons.find(s => s.number > 0)?.number ?? d.seasons[0]?.number ?? null
})
const { data: episodes, error: epError, reload: reloadEps } = useLoad(async s => (season.value == null ? null : await api.get<Episode[]>(`/titles/${id}/episodes`, { season: season.value }, s)), [season])
const { data: similar } = useLoad(() => api.get<TitleCard[]>(`/titles/${id}/similar`))

// ─── Аниме: сведения с AniList. Чего сервер ещё не знает, спрашиваем отдельно, не задерживая страницу ───
const asked = shallowRef<AnimeInfo | null>(null)
const asking = ref(true)
const info = computed(() => data.value?.animeInfo ?? asked.value)
watch(data, async (d) => {
  if (!d) return
  if (d.animeInfo === null && d.anime && d.externalIds?.anilist) {
    try { asked.value = await api.get<AnimeInfo | null>(`/titles/${id}/anime`); if (asked.value?.fillers) reloadEps() }
    catch { /* не ответили — страница и без этого полная */ }
  }
  asking.value = false
}, { once: true })
const cast = computed(() => { const shown = new Set(info.value?.characters.map(c => c.actor?.personId)); return [...(data.value?.cast ?? []).filter(p => !shown.has(p.id)), ...(data.value?.crew ?? [])] })
const facts = computed(() => (info.value ? ([['format', info.value.format], ['source', info.value.source], ['airing', info.value.status]] as const).filter(x => x[1]) : []))
/** У аниме статус на виду, у остального — когда он не сводится к «в списке или нет» */
const marked = computed(() => !!data.value && data.value.myStatus !== undefined && (data.value.anime || ['paused', 'dropped'].includes(data.value.myStatus ?? '')))
const pals = shallowRef<TitleFriend[]>([])
const skipFillers = computed({
  get: () => !!data.value?.prefs.skipFillers,
  set: async (v) => {
    try { await api.put(`/titles/${id}/prefs`, { skipFillers: v }); reload() }
    catch (e) { ui.toast(fmt.error(e)) }
  },
})

// ─── Смотреть вместе ───
const { create: createRoom } = useRooms()
const room = shallowRef<Room | null>(null)
onMounted(async () => { try { room.value = (await api.get<Room[]>('/rooms')).find(r => r.title.id === id) ?? null } catch { /* без комнат тоже можно */ } })
async function together() {
  const r = await createRoom(id, target.value?.episodeId)
  if (r) navigateTo(roomLink(r))
}

const peek = ui.peek && useDiscover().idOf(ui.peek) === id ? ui.peek : null
const target = computed(() => data.value?.target)
const playTo = computed(() => {
  const link = watchLink(target.value ?? { titleId: id })
  // Не меняли — выберет сервер: он знает, что это устройство тянет
  const picked = selection.value.versionId
  return picked && picked !== data.value?.selection.versionId ? { ...link, query: { ...link.query, v: picked } } : link
})
const inList = computed(() => !!data.value && ui.inList(data.value))
/** «2023–2024 · 2 сезона · Мистика, Драма · 16+» */
const facts1 = computed(() => { const d = data.value!; return [fmt.kind(d), d.endYear && d.endYear !== d.year ? `${d.year}–${d.endYear}` : d.year, d.kind === 'series' && d.seasonCount ? t('n.seasons', d.seasonCount) : fmt.runtime(d.runtimeMs), d.genres.slice(0, 2).join(', '), d.ageRating] })
const seasonOptions = computed(() => (data.value?.seasons ?? []).map(s => ({ value: String(s.number), label: fmt.seasonName(s.number, s.name) })))
const watchedCount = computed(() => episodes.value?.filter(e => e.watched).length ?? 0)
const editing = ref(false)
const queue = useQueue()
const brokenLogo = ref(false)
const file = shallowRef<{ episodeId?: string | null, name: string } | null>(null)
const fileOpen = computed({ get: () => !!file.value, set: (o) => { if (!o) file.value = null } })
const epEditing = shallowRef<Episode | null>(null)
const ready4k = shallowRef<{ scope: UpscaleScope, name: string } | null>(null)
const ready4kOpen = computed({ get: () => !!ready4k.value, set: (o) => { if (!o) ready4k.value = null } })
const make4k = (name: string, part: Partial<UpscaleScope> = {}) => { ready4k.value = { scope: { titleId: id, ...part }, name } }
/** Из подробностей — в каталог с этим фильтром */
const catalog = (k: FilterList, v: string) => ({ path: data.value?.anime ? '/anime' : data.value?.kind === 'movie' ? '/movies' : '/series', query: { on: 'server', [k]: facetValue(v) } })
const facetsRow = computed(() => ([['cat.f.studios', 'studios', data.value?.studios], ['admin.f.genres', 'genres', data.value?.genres], ['cat.f.countries', 'countries', data.value?.countries], ['cat.f.tags', 'tags', data.value?.tags]] as const).filter(x => x[2]?.length))
const trailers = computed(() => data.value?.trailers ?? [])
const openTrailer = (x: Trailer) => (x.source === 'local' ? navigateTo({ path: `/watch/${id}`, query: { x: x.id } }) : void window.open(`https://www.youtube.com/watch?v=${encodeURIComponent(x.id)}`, '_blank', 'noopener,noreferrer'))
function trailer(el: Element) {
  if (trailers.value.length === 1) openTrailer(trailers.value[0]!)
  else ui.openMenu(t('title.trailers'), trailers.value.map(x => ({ icon: x.source === 'local' ? 'ph:play' : 'ph:arrow-square-out', label: x.name, act: () => openTrailer(x) })), el)
}
const following = ref(false)
const advising = ref(false)
const wishing = ref(false)
const { ask, busy: sending } = useFollow()
/** Фильм просят сразу, у сериала сначала спрашиваем про сезоны */
const canAsk = computed(() => auth.canAsk && !['pending', 'approved', 'declined'].includes(data.value?.request?.state ?? ''))
async function request() {
  if (data.value!.kind === 'series') wishing.value = true
  else if (await ask(id)) reload()
}
// Дела плагинов готовим заранее: меню открывается сразу
const deeds = usePluginActions(id, undefined, () => Promise.all([reload(), reloadEps()]))
const { asking: deed, asks: deedAsks } = deeds
onMounted(deeds.prepare)
function more(el: Element) {
  const d = data.value!
  ui.openMenu(d.title, [
    ...(room.value ? [{ icon: 'ph:users-three', label: t('room.joinTo', { name: room.value.host.name }), act: () => navigateTo(roomLink(room.value!)) }] : d.available && target.value ? [{ icon: 'ph:users-three', label: t('room.act'), act: together }] : []),
    ...(d.available && target.value?.state === 'resume' ? [{ icon: 'ph:arrow-counter-clockwise', label: t('act.fromStart'), act: () => navigateTo({ ...playTo.value, query: { ...playTo.value.query, t: 0 } }) }] : []),
    ...(d.available && d.kind === 'series' ? [{ icon: 'ph:shuffle', label: t('que.mix'), act: () => queue.start({ titleId: id, shuffle: true }, d.title) }] : []),
    ...(d.available && queue.items.length ? [{ icon: 'ph:queue', label: t('que.put'), act: () => queue.add({ titleId: id }, d.title) }] : []),
    ...(d.available ? [{ icon: 'ph:screencast', label: t('remote.on'), act: () => { ui.remote = { titleId: id, episodeId: target.value?.episodeId, positionMs: target.value?.positionMs, title: d.title } } }] : []),
    ...(auth.canDownload ? [{ icon: 'ph:binoculars', label: t(d.follow ? 'follow.now' : 'follow.act'), on: !!d.follow, act: () => { following.value = true } }] : []),
    ...(target.value && trailers.value.length ? [{ icon: 'ph:film-strip', label: t('title.trailer'), act: () => trailer(el) }] : []),
    { icon: 'ph:paper-plane-tilt', label: t('friends.adviseMenu'), act: () => { advising.value = true } },
    { icon: 'ph:check-circle', label: t(ui.watched(d) ? 'act.unwatched' : 'act.watched'), act: async () => { if (await setWatched(d, !ui.watched(d))) { reload(); reloadEps() } } },
    ...(!marked.value && d.myStatus !== undefined ? [{ icon: 'ph:bookmarks-simple', label: t('anime.setStatus'), act: () => statusMenu(d.title, async () => id, el, { now: d.myStatus, done: reload }) }] : []),
    { icon: 'ph:playlist', label: t('pl.put'), act: () => { ui.playlisting = { title: d.title, items: [{ titleId: id }] } } },
    { icon: 'ph:folder-plus', label: t('coll.put'), act: () => { ui.collecting = d } },
    ...(d.available && d.kind === 'movie' ? [{ icon: 'ph:file-video', label: t('file.title'), act: () => { file.value = { name: d.title } } }] : []),
    ...deeds.items.value,
    ...(auth.canFind && d.available ? [{ icon: 'ph:magnifying-glass', label: t('title.findOther'), act: () => find() }] : []),
    ...(auth.isAdmin
      ? [
          ...(auth.downloadsOn ? [{ icon: 'ph:list-magnifying-glass', label: t('manual.open'), act: () => find(undefined, true) }, { icon: 'ph:scroll', label: t('admin.history'), act: () => navigateTo({ path: '/admin/history', query: { titleId: id } }) }] : []),
          ...(d.available && isDrawn(d) ? [{ icon: 'ph:sparkle', label: t('ready4k.act'), act: () => make4k(d.title) }] : []),
          { icon: 'ph:pencil-simple', label: t('act.edit'), act: () => { editing.value = true } },
        ]
      : []),
  ], el)
}

// ─── Раздачи: тайтла ещё нет или не хватает серий ───
const finding = shallowRef<{ season: number | null, episode?: number, manual?: boolean } | null>(null)
const findOpen = computed({ get: () => !!finding.value, set: (o) => { if (!o) finding.value = null } })
const find = (episode?: number, manual = false) => { finding.value = { season: data.value?.kind === 'series' ? season.value : null, episode, manual } }
// Пришли за раздачей с витрины: открываем её сразу, но один раз
watch(data, (d) => {
  if (!d || !route.query.find) return
  if (auth.canFind && !d.available) find()
  navigateTo({ query: {} }, { replace: true })
})
const aired = (e: Episode) => !e.airDate || Date.parse(e.airDate) <= Date.now()
const lacking = computed(() => (auth.canFind || canAsk.value) && !!data.value?.available && !!episodes.value && (!episodes.value.length || episodes.value.some(e => !e.available && aired(e))))
// Серии новой загрузки появляются не сразу: минуту-другую подглядываем сами
const expect = ref(0)
useIntervalFn(() => { if (expect.value > Date.now() && (!data.value?.available || lacking.value)) { reload(); reloadEps() } }, 3000)

async function markEpisode(e: Episode, watched: boolean) {
  if (await setWatched(data.value!, watched, { episodeId: e.id })) { reloadEps(); reload() }
}
function seasonMenu(el: Element) {
  const d = data.value!
  const n = season.value!
  const name = `${d.title}. ${fmt.seasonName(n)}`
  const all = watchedCount.value < (episodes.value?.length ?? 0)
  ui.openMenu(fmt.seasonName(n), [
    { icon: all ? 'ph:check-circle' : 'ph:eye-slash', label: t(all ? 'title.markSeason' : 'title.unmarkSeason'), act: markSeason },
    ...(info.value?.fillers ? [{ icon: 'ph:fast-forward', label: t('anime.skipFillers'), on: skipFillers.value, act: () => { skipFillers.value = !skipFillers.value } }] : []),
    ...(lacking.value && data.value!.follow && auth.canFind ? [{ icon: 'ph:magnifying-glass', label: t('title.findRest'), act: () => find() }] : []),
    { icon: 'ph:shuffle', label: t('que.mix'), act: () => queue.start({ titleId: id, season: n, shuffle: true }, name) },
    ...(queue.items.length ? [{ icon: 'ph:queue', label: t('que.put'), act: () => queue.add({ titleId: id, season: n }, name) }] : []),
    { icon: 'ph:playlist', label: t('pl.put'), act: () => { ui.playlisting = { title: name, items: [{ season: { titleId: id, number: n } }] } } },
    ...(auth.isAdmin && isDrawn(d) ? [{ icon: 'ph:sparkle', label: t('ready4k.act'), act: () => make4k(name, { season: n }) }] : []),
  ], el)
}
async function markSeason() {
  const all = watchedCount.value < (episodes.value?.length ?? 0)
  if (await setWatched(data.value!, all, { season: season.value! })) { reloadEps(); reload() }
}
const links = computed(() => {
  const x = data.value?.externalIds
  if (!x) return []
  return [
    x.tmdb && { name: 'TMDB', to: `https://www.themoviedb.org/${data.value!.kind === 'movie' ? 'movie' : 'tv'}/${x.tmdb}` },
    x.imdb && { name: 'IMDb', to: `https://www.imdb.com/title/${x.imdb}/` },
    x.anilist && { name: 'AniList', to: `https://anilist.co/anime/${x.anilist}` },
    x.tvmaze && { name: 'TVmaze', to: `https://www.tvmaze.com/shows/${x.tvmaze}` },
  ].filter(Boolean) as { name: string, to: string }[]
})
const calm = useCalm()
const jump = (hash: string) => document.getElementById(hash)?.scrollIntoView({ behavior: calm.value ? 'auto' : 'smooth' })
</script>

<template>
  <div v-if="error && !data" class="page--plain"><ErrorBlock :error="error" @retry="reload" /></div>
  <TitlePeek v-else-if="!data" :d="peek" />
  <div v-else class="page page--title">
    <section class="hero" :aria-label="data.title">
      <FadeImg v-if="peek?.backdropUrl" class="hero__img hero__img--peek" :srcset="imgWide(peek.backdropUrl)" :sizes="WIDE" :src="imgUrl(peek.backdropUrl, 1920)" />
      <FadeImg v-if="data.backdrop" class="hero__img" :srcset="imgWide(data.backdrop)" :sizes="WIDE" :src="imgUrl(data.backdrop, 1920)" fetchpriority="high" />
      <div class="hero__scrim" aria-hidden="true" />
      <button class="back only-phone" type="button" :aria-label="$t('act.back')" @click="$router.back()"><Ic n="ph:caret-left" /></button>
      <div class="hero__body">
        <h1 v-if="data.logo && !brokenLogo" class="hero__logo"><img :src="imgUrl(data.logo, 780)" :alt="data.title" @error="brokenLogo = true"></h1>
        <h1 v-else class="display" :class="headingSize(data.title)">{{ data.title }}</h1>
        <p class="meta"><Dots :parts="facts1" /><span v-if="data.height && data.height >= 2000" class="badge">4K</span></p>
        <ScoreLine :title="data" :friends="pals"><TitleFriends v-model="pals" :title-id="id" /></ScoreLine>
        <div class="actions actions--title">
          <NuxtLink v-if="target" class="btn btn--play" :to="playTo"><Ic n="ph:play-fill" /><span>{{ playLabel(target) }}</span><span v-if="target.state === 'resume'" class="btn__note">{{ fmt.left(target) }}</span></NuxtLink>
          <button v-else-if="auth.canFind" type="button" class="btn btn--play" @click="find()"><Ic n="ph:magnifying-glass" /><span>{{ $t('title.find') }}</span></button>
          <button v-else-if="canAsk" type="button" class="btn btn--play" :disabled="sending" @click="request"><Ic n="ph:hand-waving" /><span>{{ $t('request.act') }}</span></button>
          <p v-else class="hero__none">{{ $t('title.notYet') }}</p>
          <StatusButton v-if="marked" :title="data" @changed="reload()" />
          <button v-else class="btn btn--ghost" :class="{ 'is-on': inList }" type="button" :aria-pressed="inList" @click="toggleList(data).then(() => reload())"><Ic :n="inList ? 'ph:check' : 'ph:plus'" /><span>{{ $t(inList ? 'title.inList' : 'title.toList') }}</span></button>
          <ScoreButton :title="data" />
          <button v-if="!target && trailers.length" class="round-btn round-btn--label" type="button" :title="$t('title.trailer')" @click="trailer($event.currentTarget as Element)"><Ic n="ph:film-strip" /><span>{{ $t('title.trailer') }}</span></button>
          <button class="round-btn round-btn--label" type="button" aria-haspopup="menu" :title="$t('nav.more')" @click="more($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /><span>{{ $t('nav.more') }}</span></button>
        </div>
        <StatusLine :title="data" :part="data.seasons.length ? 'ask' : 'all'" @edit="following = true" @ask="wishing = data.kind === 'series'; data.kind === 'movie' && ask(id).then(reload)" @changed="reload(); reloadEps()" />
        <PremiereLine v-if="data.premiere && data.externalIds?.tmdb" :title="data" :p="data.premiere" :tmdb="data.externalIds.tmdb" />
        <RecallLine v-if="target" :target="target" :title="data.title" />
        <Overview v-if="data.overview" :key="data.id" :text="data.overview" />
        <PrefsLine v-model="selection" v-model:open="prefsOpen" :title-id="id" :series="data.kind === 'series'" :versions="data.versions" :prefs="data.prefs" />
        <SoundtrackChip :title-id="id" />
      </div>
    </section>
    <div id="prefs-slot" />

    <nav class="subnav scroll-x" :aria-label="$t('title.sections')">
      <a v-if="data.seasons.length" href="#s-episodes" @click.prevent="jump('s-episodes')">{{ $t('title.episodes') }}</a>
      <a v-if="data.franchise.length" href="#s-order" @click.prevent="jump('s-order')">{{ $t('title.order') }}</a>
      <a v-if="data.extras?.length" href="#s-extras" @click.prevent="jump('s-extras')">{{ $t('title.extras') }}</a>
      <a v-if="similar?.length" href="#s-similar" @click.prevent="jump('s-similar')">{{ $t('title.similar') }}</a>
      <a v-if="info?.characters.length" href="#s-characters" @click.prevent="jump('s-characters')">{{ $t('anime.characters') }}</a>
      <a v-if="cast.length" href="#s-people" @click.prevent="jump('s-people')">{{ $t('title.people') }}</a>
      <a href="#s-details" @click.prevent="jump('s-details')">{{ $t('title.details') }}</a>
    </nav>

    <section v-if="data.seasons.length" id="s-episodes" class="block" :aria-label="$t('title.episodes')">
      <div class="block__head block__head--eps">
        <h2 class="block__title" :class="{ 'sr-only': data.seasons.length > 1 }">{{ $t('title.episodes') }}</h2>
        <Pick v-if="data.seasons.length > 1" class="select--title" :model-value="String(season)" :label="$t('title.season')" :options="seasonOptions" @update:model-value="season = Number($event)" />
        <button v-if="lacking && !data.follow" type="button" class="btn btn--text ml-auto" @click="auth.canFind ? find() : wishing = true"><Ic :n="auth.canFind ? 'ph:magnifying-glass' : 'ph:hand-waving'" />{{ $t(auth.canFind ? 'title.findRest' : 'request.rest') }}</button>
        <button v-if="episodes?.length && data.available" type="button" class="icon-btn icon-btn--sm" :class="{ 'ml-auto': !lacking || data.follow }" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: fmt.seasonName(season!) })" @click="seasonMenu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
      </div>
      <div class="epsabout">
        <AnimeLine :info="info" :asking="!!data.anime && !!data.externalIds?.anilist && data.animeInfo !== undefined && asking" :seen="episodes?.length && data.available ? $t('title.watchedOf', { n: watchedCount, total: episodes.length }) : null" />
        <DubLine v-if="data.dubs?.length" :list="data.dubs" />
        <StatusLine :title="data" part="follow" @edit="following = true" @changed="reload(); reloadEps()" />
      </div>
      <div class="eplist">
        <ErrorBlock v-if="epError" :error="epError" @retry="reloadEps" />
        <template v-else-if="episodes"><EpisodeRow v-for="e in episodes" :key="e.id" :e="e" :title-id="id" :current="e.id === target?.episodeId" :can-find="auth.canFind && aired(e)" :absent="!data.available" :show="data.title" :drawn="isDrawn(data)" @file="file = { episodeId: e.id, name: `${data.title}. ${fmt.seasonEp(e.season, e.number)}` }" @changed="reload(); reloadEps()" @edit="epEditing = e" @make4k="make4k(`${data.title}. ${fmt.seasonEp(e.season, e.number)}`, { episodeId: e.id })" @watched="markEpisode(e, $event)" @find="find(e.number)" /></template>
        <template v-else><div v-for="n in 4" :key="n" class="eprow"><span class="sk aspect-video" /><span class="grid gap-2"><span class="sk h-4 w-1/3" /><span class="sk h-3 w-2/3" /></span></div></template>
      </div>
    </section>

    <div v-if="data.franchise.length" id="s-order">
      <ShelfRow block :title="$t('title.order')" :reason="$t('title.orderNote')" :to="data.saga ? `/saga/${data.saga.id}` : null">
        <component :is="f.available && !f.current ? Link : 'div'" v-for="(f, i) in data.franchise" :key="f.titleId" class="fr" :class="{ 'is-current': f.current }" :to="`/title/${f.titleId}`">
          <span class="fr__media"><Art :src="f.backdrop" :w="280" title="" /><span class="fr__num">{{ i + 1 }}</span></span>
          <span class="fr__title">{{ f.title }}</span><span class="fr__meta"><Dots :parts="[f.relation, f.year]" /></span>
          <span class="fr__status" :class="{ 'is-upcoming': !f.available }">{{ $t(f.current ? 'title.here' : !f.available ? 'title.notOnServer' : f.watched ? 'title.watched' : 'title.notStarted') }}</span>
        </component>
      </ShelfRow>
    </div>

    <div v-if="data.extras?.length" id="s-extras">
      <ShelfRow block :title="$t('title.extras')">
        <div v-for="x in data.extras" :key="x.id" class="card card--still">
          <NuxtLink class="card__link" :to="{ path: `/watch/${id}`, query: { x: x.id } }">
            <span class="card__media"><Art :src="x.still" :w="360" :title="x.title" /><span class="eprow__play"><Ic n="ph:play-fill" /></span></span>
            <span class="card__title">{{ x.title }}</span><span class="card__sub"><Dots :parts="[$t(`title.extra.${x.kind}`), x.durationMs && clock(x.durationMs)]" /></span>
          </NuxtLink>
        </div>
      </ShelfRow>
    </div>

    <div v-if="similar?.length" id="s-similar"><ShelfRow block :title="$t('title.similar')"><TitleTile v-for="s in similar" :key="s.id" :t="s" /></ShelfRow></div>
    <div v-if="info?.characters.length" id="s-characters"><ShelfRow block :title="$t('anime.characters')"><CharCard v-for="(c, i) in info.characters" :key="i" :c="c" /></ShelfRow></div>
    <div v-if="cast.length" id="s-people"><ShelfRow block :title="$t('title.people')"><PersonCard v-for="(p, i) in cast" :key="p.id + i" :p="p" /></ShelfRow></div>

    <PluginSections :key="id" :title-id="id" />

    <section id="s-details" class="block" :aria-label="$t('title.details')">
      <h2 class="block__title">{{ $t('title.details') }}</h2>
      <dl class="details">
        <div v-if="data.originalTitle"><dt>{{ $t('admin.f.original') }}</dt><dd>{{ data.originalTitle }}<template v-if="data.nativeTitle && data.nativeTitle !== data.originalTitle"><br><span lang="ja">{{ data.nativeTitle }}</span></template></dd></div>
        <div v-if="data.tagline"><dt>{{ $t('edit.f.tagline') }}</dt><dd>{{ data.tagline }}</dd></div>
        <div v-if="data.saga"><dt>{{ $t('film.saga') }}</dt><dd><NuxtLink class="quiet" :to="`/saga/${data.saga.id}`">{{ data.saga.name }}</NuxtLink></dd></div>
        <div v-for="[label, k, list] in facetsRow" :key="k"><dt>{{ $t(label) }}</dt><dd><template v-for="(v, i) in list" :key="v"><template v-if="i">, </template><NuxtLink class="quiet" :to="catalog(k, v)">{{ v }}</NuxtLink></template></dd></div>
        <div v-if="!data.studios?.length && info?.studios.length"><dt>{{ $t('cat.f.studios') }}</dt><dd>{{ info.studios.join(', ') }}</dd></div>
        <div v-for="[k, v] in facts" :key="k"><dt>{{ $t(`anime.fact.${k}`) }}</dt><dd>{{ k === 'airing' && v === 'FINISHED' && info?.announced ? $t('anime.announced') : $t(`anime.${k}.${v}`) }}</dd></div>
        <div v-if="data.versions.length" class="wide"><dt>{{ $t('title.versions') }}</dt><dd v-for="v in data.versions" :key="v.id">{{ v.label }} — {{ codecName(v.codec) }}, {{ fmt.size(v.sizeBytes) }}</dd><dd v-if="data.kind === 'movie'"><button type="button" class="quiet" @click="file = { name: data.title }">{{ $t('file.title') }}</button></dd></div>
        <div v-if="links.length"><dt>{{ $t('title.links') }}</dt><dd><template v-for="(l, i) in links" :key="l.name"><template v-if="i">, </template><a class="quiet" :href="l.to" target="_blank" rel="noopener noreferrer">{{ l.name }}</a></template></dd></div>
      </dl>
    </section>
    <footer class="foot"><Glyph /><span>{{ $t('title.added', { date: fmt.date(data.addedAt, { day: 'numeric', month: 'long', year: 'numeric' }) }) }}</span></footer>
    <Modal v-model:open="findOpen" wide still :title="$t('title.releases')"><ReleasePicker v-if="finding" :title="data" :season="finding.season" :episode="finding.episode" :by-hand="finding.manual" @added="expect = Date.now() + 120_000" @close="finding = null" /></Modal>
    <AdviseDialog v-model:open="advising" :title-id="id" :name="data.title" />
    <FollowDialog v-if="auth.canDownload" v-model:open="following" :title="data" :follow="data.follow" :seasons="data.seasons" :current="season" @saved="reload" />
    <AskDialog v-else v-model:open="wishing" :title="data" :season="data.available ? season : null" @saved="reload" />
    <FileDialog v-model:open="fileOpen" :title-id="id" :episode-id="file?.episodeId" :name="file?.name ?? ''" />
    <EditDialog v-if="auth.isAdmin" v-model:open="editing" :t="data" @saved="brokenLogo = false; reload()" />
    <Confirm v-if="deed" v-model:open="deedAsks" :title="deed.label" :text="deed.confirm ?? undefined" :action="deed.label" @confirm="deeds.run(deed)" />
    <Ready4k v-if="auth.isAdmin && ready4k" v-model:open="ready4kOpen" :scope="ready4k.scope" :name="ready4k.name" @changed="reload" />
    <EpisodeEdit v-if="auth.isAdmin" :e="epEditing" @close="epEditing = null" @saved="reloadEps" />
  </div>
</template>
