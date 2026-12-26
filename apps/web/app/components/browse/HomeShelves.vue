<script setup lang="ts">
import type { ContinueItem, DiscoverItem, Section } from '~/api/types'
import { api } from '~/api/client'
const props = defineProps<{ shelves: HomeRow[], first?: boolean, section?: Section }>()
const { t } = useI18n()
const ui = useUi()
const fmt = useFmt()
const { setWatched } = useTitleActions()
const hidden = reactive(new Set<string>())

async function hide(i: ContinueItem, how: 'watched' | 'hidden') {
  hidden.add(i.title.id)
  if (how === 'watched') {
    const ok = await setWatched(i.title, true, i.target.episodeId ? { episodeId: i.target.episodeId } : {})
    if (!ok) hidden.delete(i.title.id)
    else ui.toast(t('act.watchedDone', { title: i.title.title }))
    return
  }
  // «Вернуть» должно работать честно: на сервер уходит только когда уведомление закрылось
  let back = false
  ui.toast(t('act.hidden', { title: i.title.title }), { action: t('act.undo'), onAction: () => { back = true; hidden.delete(i.title.id) } })
  setTimeout(async () => {
    if (back) return
    try { await api.del(`/continue/${i.title.id}`) }
    catch (e) { hidden.delete(i.title.id); ui.toast(fmt.error(e)) }
  }, 6200)
}
// Скрытое до того, как полки открылись, не показываем вовсе; скрытое сейчас остаётся местом с «Вернуть»
const { isGone } = useTaste()
const gone = new Set(Object.keys(ui.tastes).filter(k => ['less', 'hide'].includes(ui.tastes[k] ?? '')))
const stays = (x: Advised) => !gone.size || !isGone(x) || !tasteKeys(x).some(k => gone.has(k))
const visible = computed(() => props.shelves
  .map(s => (s.kind === 'continue' ? { ...s, items: s.items.filter(i => !hidden.has(i.title.id)) } : s.kind === 'explore' ? { ...s, items: s.items.filter(stays) } : s.kind === 'titles' ? { ...s, items: s.items.filter(c => !c.reason || stays(c)) } : s))
  .filter(s => s.items.length) as HomeRow[])
// Первая полка тайтлов — кадрами, остальные — постерами: ряд не сливается в одинаковую стену
/** На полке с переключателем открыта другая */
const picked = reactive<Record<string, { id: string, items: DiscoverItem[] }>>({})
const wideItems = (s: HomeRow) => (s.kind === 'explore' ? picked[s.id]?.items ?? s.items : [])
const heading = (s: HomeRow) => (s.kind === 'brands' ? t('explore.brands') : s.kind === 'sagas' ? t('film.sagas') : s.kind === 'explore' && s.choices?.length ? t('film.byTime') : s.title)
const stillId = computed(() => visible.value.find(s => s.kind !== 'continue' && s.kind !== 'brands')?.id)
function all(s: HomeRow) {
  if (s.kind === 'titles' && s.query) return `/browse?${s.query}&title=${encodeURIComponent(s.title)}`
  if (s.kind === 'explore' && s.more) return `/explore/${encodeURIComponent(picked[s.id]?.id ?? s.id)}${props.section ? `?section=${props.section}` : ''}`
  return s.kind === 'own' ? ownPath(s.shelf) : null
}
</script>

<template>
  <template v-for="(s, i) in visible" :key="s.kind + s.id"><ShelfRow :title="heading(s)" :reason="'reason' in s ? s.reason : null" :icon="shelfIcon(s)" :first="first && i === 0" :to="all(s)">
    <template v-if="s.id === 'for-you'" #head><NuxtLink class="btn btn--text shelf__do" to="/pick">{{ $t('wtw.title') }}</NuxtLink></template>
    <template v-else-if="s.kind === 'explore' && (s.choices?.length || s.tabs?.length)" #head><ShelfSwitch :shelf="s" :section="section" @pick="picked[s.id] = $event" /></template>
    <template v-if="s.kind === 'own'" #tools><OwnShelfMenu :s="s.shelf" /></template>
    <template v-if="s.kind === 'continue'"><ContinueCard v-for="c in s.items" :key="c.title.id" :item="c" @hide="hide(c, $event)" /></template>
    <template v-else-if="s.kind === 'explore'"><DiscoverTile v-for="(d, n) in wideItems(s)" :key="discoverKey(d)" :d="d" :still="s.id === stillId" :shelf="s.id" :place="n" /></template>
    <template v-else-if="s.kind === 'brands'"><BrandTile v-for="b in s.items" :key="b.id" :b="b" :section="section" /></template>
    <template v-else-if="s.kind === 'sagas'"><SagaCard v-for="x in s.items" :key="x.id" :s="x" /></template>
    <template v-else-if="s.kind === 'own'"><template v-for="x in s.items"><DiscoverTile v-if="'provider' in x" :key="discoverKey(x)" :d="x" :still="s.id === stillId" /><TitleTile v-else :key="x.id" :t="x" :still="s.id === stillId" /></template></template>
    <template v-else><TitleTile v-for="(c, n) in s.items" :key="c.id" :t="c" :still="s.id === stillId" :shelf="isPersonal(s.id) ? s.id : undefined" :place="n" /></template>
  </ShelfRow><slot v-if="i === 0" /></template>
</template>
