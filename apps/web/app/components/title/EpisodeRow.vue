<script setup lang="ts">
import type { Episode } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ e: Episode, titleId: string, current?: boolean, compact?: boolean, positionMs?: number, /** можно поискать раздачу с этой серией */ canFind?: boolean, /** нет всего тайтла: не повторяем это в каждой строке */ absent?: boolean, /** имя тайтла: для плейлиста и пульта */ show?: string, /** аниме или мультфильм */ drawn?: boolean }>()
const emit = defineEmits<{ watched: [value: boolean], pick: [], find: [], file: [], edit: [], make4k: [], changed: [] }>()
const auth = useAuth()
const queue = useQueue()
const { act } = useAct()
const loved = ref(props.e.favorite)
watch(() => props.e.favorite, (v) => { loved.value = v })
async function love() {
  const v = !loved.value
  loved.value = v
  if (await act(() => api.put(`/episodes/${props.e.id}/favorite`, { value: v }))) ui.toast(t(v ? 'love.added' : 'love.removed', { title: name.value }))
  else loved.value = !v
}
const ui = useUi()
const fmt = useFmt()
const { t } = useI18n()
const pos = computed(() => props.positionMs ?? props.e.positionMs)
const progress = computed(() => (props.e.durationMs && pos.value > 0 && (!props.e.watched || props.current) ? pos.value / props.e.durationMs : 0))
const spoilers = useSpoilers()
// В плеере текущая серия — та, что на экране: прятать в ней нечего
const secret = computed(() => !(props.compact && props.current) && spoilers.hidden(props.e))
const name = computed(() => (!secret.value && props.e.title) || t('fmt.episode', { n: props.e.number }))
const status = computed(() => {
  if (!props.e.available) return props.e.airDate && Date.parse(props.e.airDate) > Date.now() ? t('title.airs', { date: fmt.date(props.e.airDate) }) : props.absent ? '' : t('title.noFile')
  if (props.current) return props.compact ? t('player.watchingNow') : progress.value ? `${t('title.watching')} · ${fmt.left({ positionMs: pos.value, durationMs: props.e.durationMs ?? 0 })}` : t('title.nextEp')
  return progress.value ? fmt.left({ positionMs: pos.value, durationMs: props.e.durationMs ?? 0 }) : ''
})
/** Озвучка есть почти всегда: говорим только о том, чем серия отличается */
const notes = computed(() => [props.e.recap ? t('anime.recap') : props.e.filler && t('anime.filler'), props.e.available && !props.e.hasDub && props.e.hasSubs && t('title.subs')])
const deeds = usePluginActions(() => props.titleId, () => props.e.id, () => emit('changed'))
const { asking: deed, asks: deedAsks } = deeds
async function menu(el: Element) {
  await deeds.soon()
  const e = props.e
  const title = `${props.show ? `${props.show}. ` : ''}${name.value}`
  ui.openMenu(name.value, [
    ...(secret.value ? [{ icon: 'ph:eye', label: t('spoil.show'), act: () => { ui.revealed.add(e.id) } }] : []),
    ...(pos.value > 0 ? [{ icon: 'ph:arrow-counter-clockwise', label: t('act.fromStart'), act: () => navigateTo({ path: `/watch/${props.titleId}`, query: { e: e.id, t: 0 } }) }] : []),
    { icon: e.watched ? 'ph:eye-slash' : 'ph:check-circle', label: t(e.watched ? 'act.unwatchedEp' : 'act.watchedEp'), act: () => emit('watched', !e.watched) },
    // Прежний сервер серий в любимом не знает
    ...(loved.value !== undefined ? [{ icon: loved.value ? 'ph:heart-fill' : 'ph:heart', label: t(loved.value ? 'love.drop' : 'love.add'), act: love }] : []),
    ...(queue.items.length ? [{ icon: 'ph:queue', label: t('que.put'), act: () => queue.add({ titleId: props.titleId, season: e.season }, name.value, false, e.id) }] : []),
    { icon: 'ph:playlist', label: t('pl.put'), act: () => { ui.playlisting = { title, items: [{ episodeId: e.id }] } } },
    { icon: 'ph:screencast', label: t('remote.on'), act: () => { ui.remote = { titleId: props.titleId, episodeId: e.id, positionMs: pos.value, title } } },
    { icon: 'ph:file-video', label: t('file.title'), act: () => emit('file') },
    ...deeds.items.value,
    ...(auth.isAdmin && props.drawn ? [{ icon: 'ph:sparkle', label: t('ready4k.act'), act: () => emit('make4k') }] : []),
    ...(auth.isAdmin ? [{ icon: 'ph:pencil-simple', label: t('edit.episode'), act: () => emit('edit') }] : []),
  ], el)
}
const press = usePress(el => menu(el.querySelector('.eprow__media')!))
const NuxtLink = resolveComponent('NuxtLink')
/** Серии на сервере нет, но её можно найти: вся строка ведёт к раздачам */
const finds = computed(() => !!props.canFind && !props.e.available)
const tag = computed(() => (finds.value ? 'button' : !props.e.available ? 'div' : props.compact ? 'button' : NuxtLink))
const tap = () => { if (finds.value) emit('find'); else if (props.compact && props.e.available) emit('pick') }
</script>

<template>
  <div class="epwrap" :class="{ 'is-missing': !e.available && !absent && !finds }" v-on="press.on" @click.capture="press.clickCapture">
    <component :is="tag" class="eprow" :class="{ 'is-watched': e.watched && !current, 'is-current': current, 'eprow--find': finds }" :to="e.available && !compact ? watchLink({ titleId, episodeId: e.id }) : undefined" :type="compact || finds ? 'button' : undefined" :title="finds ? $t('title.findEp', { n: e.number }) : undefined" :aria-current="current || undefined" @click="tap">
      <span class="eprow__media" :class="{ spoil: secret }">
        <Art :src="e.still" :w="compact ? 160 : 240" :title="name" />
        <span v-if="e.watched && !current" class="eprow__done" role="img" :aria-label="$t('title.watched')"><Ic n="ph:check-circle-fill" /></span>
        <span v-if="e.available || finds" class="eprow__play"><Ic n="ph:play-fill" /></span>
        <Spoiler v-if="secret" :id="e.id" />
        <ProgressLine v-if="progress > 0" class="progress--card" :value="progress" />
      </span>
      <span class="eprow__body">
        <span class="eprow__line"><span class="eprow__n" :data-word="$t('fmt.epWord')">{{ e.number }}</span><span class="eprow__title">{{ name }}</span><span v-if="e.durationMs" class="eprow__dur">{{ fmt.runtime(e.durationMs) }}</span></span>
        <span v-if="!compact && e.overview && !secret" class="eprow__desc">{{ e.overview }}</span>
        <span v-if="status || notes.some(Boolean) || loved" class="eprow__tags"><span v-if="status" class="eprow__status">{{ status }}</span><span :title="e.filler || e.recap ? $t(e.recap ? 'anime.recapNote' : 'anime.fillerNote') : undefined"><Dots :parts="notes" /></span><Ic v-if="loved" n="ph:heart-fill" class="eprow__love" :aria-label="$t('love.is')" /></span>
      </span>
    </component>
    <button v-if="!compact && e.available" class="icon-btn icon-btn--sm eprow__more" type="button" :aria-label="$t('act.moreTitle', { title: name })" aria-haspopup="menu" @click="menu($event.currentTarget as Element)"><Ic n="ph:dots-three-bold" /></button>
    <Confirm v-if="deed" v-model:open="deedAsks" :title="deed.label" :text="deed.confirm ?? undefined" :action="deed.label" @confirm="deeds.run(deed)" />
  </div>
</template>
