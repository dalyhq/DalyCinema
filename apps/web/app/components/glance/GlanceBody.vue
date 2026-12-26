<script setup lang="ts">
import type { Glance, PlayTarget, TitleCard } from '~/api/types'
import { api } from '~/api/client'
// Быстрый просмотр: кадр или беззвучный трейлер, сведения и главные действия. Один и тот же на раскрытой карточке и на листе
const props = defineProps<{ x: Advised, /** что запустит кнопка, если уже известно */ target?: PlayTarget, /** имя уже сказано в шапке листа */ named?: boolean }>()
const emit = defineEmits<{ go: [], menu: [], loaded: [] }>()
const ui = useUi()
const auth = useAuth()
const fmt = useFmt()
const { t } = useI18n()
const calm = useCalm()
const { idOf, adopt, link, inList, toggle, busy: adding } = useDiscover()
const { toggleList, rate, playLabel } = useTitleActions()
const { busy: rating, act } = useAct()

const wide = computed(() => (isWide(props.x) ? props.x : null))
const id = computed(() => (wide.value ? idOf(wide.value) : props.x.id as string))
// Не ответил — остаётся то, что известно и без него
const { data } = useLoad(async (s) => { const own = id.value; return own ? await api.get<Glance>(`/titles/${own}/glance`, undefined, s) : null })
watch(data, d => d && nextTick(() => emit('loaded')))

const card = computed(() => data.value?.card ?? (wide.value ? null : props.x as TitleCard))
const target = computed(() => data.value?.target ?? props.target)
const here = computed(() => (data.value ? !!data.value.target : wide.value?.available ?? true))
const art = computed(() => card.value?.backdrop ?? card.value?.poster ?? wide.value?.backdropUrl ?? wide.value?.posterUrl)
const logo = ref(true)
const listed = computed(() => (wide.value ? inList(wide.value) : ui.inList(props.x as TitleCard)))
const liked = computed(() => ui.liked({ id: id.value ?? '', liked: card.value?.liked ?? 0 }) === 1)
const score = computed(() => (id.value ? ui.score({ id: id.value, myScore: card.value?.myScore }) : null))
const progress = computed(() => (target.value?.positionMs && target.value.durationMs ? target.value.positionMs / target.value.durationMs : 0))
const facts = computed(() => {
  const c = card.value
  return [
    fmt.kind(props.x), props.x.year, c && (c.kind === 'series' ? !!c.seasonCount && t('n.seasons', c.seasonCount) : fmt.runtime(c.runtimeMs)),
    c?.ageRating, (c?.height ?? 0) >= 2000 && '4K',
  ]
})
const to = (find = false) => (wide.value ? link(wide.value, find) : { path: `/title/${id.value}`, query: find ? { find: '1' } : {} })

/** Трейлер играет, только если движение не мешает и трафик не берегут */
const saver = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData
const trailer = computed(() => (calm.value || saver ? null : data.value?.trailer))
const playing = ref(false)

const like = () => act(async () => { await rate({ id: id.value ?? await adopt(wide.value!), liked: card.value?.liked ?? 0 }, 1) })
const list = () => (wide.value ? toggle(wide.value) : toggleList(props.x as TitleCard))
function go() { if (wide.value) ui.peek = wide.value; emit('go') }
</script>

<template>
  <NuxtLink class="glance__media" :to="to()" draggable="false" tabindex="-1" aria-hidden="true" @click="go">
    <Art :src="art" :w="420" title="" eager />
    <video v-if="trailer" class="glance__video" :class="{ 'is-on': playing }" :src="trailer.url" muted autoplay loop playsinline disablepictureinpicture disableremoteplayback @playing="playing = true" @error="playing = false" />
    <img v-if="!named && x.logo && logo" class="glance__logo" :src="imgUrl(x.logo, 420)" alt="" @error="logo = false">
    <ProgressLine v-if="progress" class="progress--card" :value="progress" />
  </NuxtLink>
  <div class="glance__body">
    <p v-if="!named && !(x.logo && logo)" class="glance__title">{{ x.title }}</p>
    <div class="glance__acts">
      <NuxtLink v-if="here" class="btn btn--sm btn--play" :to="watchLink(target ?? { titleId: id! })" @click="go"><Ic n="ph:play-fill" /><span class="truncate">{{ playLabel(target) }}</span></NuxtLink>
      <NuxtLink v-else class="btn btn--sm btn--ghost" :to="to(auth.canFind)" @click="go"><Ic :n="auth.canFind ? 'ph:magnifying-glass' : 'ph:info'" /><span class="truncate">{{ $t(auth.canFind ? 'title.find' : 'act.info') }}</span></NuxtLink>
      <button class="icon-btn" type="button" :disabled="adding" :aria-pressed="listed" :aria-label="$t(listed ? 'act.listRemove' : 'act.listAdd')" :title="$t(listed ? 'act.listRemove' : 'act.listAdd')" @click="list"><Ic :n="adding ? 'ph:circle-notch' : listed ? 'ph:check' : 'ph:plus'" :class="{ spin: adding }" /></button>
      <button v-if="score" class="icon-btn is-on" type="button" aria-haspopup="dialog" :aria-label="$t('score.change', { n: score })" @click="ui.openScore({ id: id!, title: x.title, liked: card?.liked ?? 0, myScore: score }, $event.currentTarget as Element)"><b>{{ score }}</b></button>
      <button v-else class="icon-btn" type="button" :disabled="rating" :aria-pressed="liked" :aria-label="$t('act.like')" :title="$t('act.like')" @click="like"><Ic :n="liked ? 'ph:thumbs-up-fill' : 'ph:thumbs-up'" /></button>
      <button class="icon-btn" type="button" aria-haspopup="menu" :aria-label="$t('act.moreTitle', { title: x.title })" @click="$emit('menu')"><Ic n="ph:dots-three-bold" /></button>
    </div>
    <p class="glance__meta"><Dots :parts="facts" :rating="x.rating" /></p>
    <p v-if="progress || x.genres.length" class="glance__meta"><Dots :parts="[x.genres.slice(0, progress ? 2 : 3).join(', '), !!progress && fmt.left(target!)]" /></p>
    <p v-if="x.overview" class="glance__about">{{ x.overview }}</p>
    <NuxtLink class="glance__link" :to="to()" @click="go">{{ $t('act.info') }}<Ic n="ph:caret-right" /></NuxtLink>
  </div>
</template>
