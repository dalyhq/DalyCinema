<script setup lang="ts">
import type { CatalogSize, CatalogView, DiscoverItem, ExplorePage, Page, TitleCard } from '~/api/types'
import { api } from '~/api/client'
// Сетка с подгрузкой: следующая страница запрашивается за экран до конца. explore — полка, студия или весь каталог витрины,
// path — любой другой адрес с теми же страницами
const props = withDefaults(defineProps<{ query: Record<string, string | number | boolean | undefined>, explore?: string, path?: string, view?: CatalogView, size?: CatalogSize, /** можно выделять несколько */ pickable?: boolean }>(), { view: 'poster', size: 'm' })
const emit = defineEmits<{ total: [n: number | null], page: [p: ExplorePage], fail: [] }>()
type Item = TitleCard | DiscoverItem
const items = shallowRef<Item[]>([])
const next = ref<string | number | null>(null)
const pending = ref(true)
const error = shallowRef<unknown>(null)
const end = useTemplateRef<HTMLElement>('end')
const keyOf = (i: Item) => ('provider' in i ? discoverKey(i) : i.id)
let run = 0
const key = computed(() => JSON.stringify([props.explore ?? props.path, props.query]))
const total = ref<number | null>(null)
async function fetchPage(at: string | number | null): Promise<{ items: Item[], next: string | number | null }> {
  if (props.explore || props.path) {
    const p = await api.get<ExplorePage>(props.path ?? `/explore/${encodeURIComponent(props.explore!)}`, { ...props.query, page: at ?? 1 })
    emit('page', p)
    return { items: p.items, next: p.page < p.pages ? p.page + 1 : null }
  }
  const p = await api.get<Page<TitleCard>>('/titles', { limit: 60, ...props.query, cursor: at })
  if (at == null) { total.value = p.total ?? null; emit('total', total.value) }
  return { items: p.items, next: p.nextCursor ?? null }
}
async function load(reset = false) {
  if (reset) { run++; next.value = null }
  else if (pending.value || next.value == null) return
  const own = run
  pending.value = true
  error.value = null
  try {
    // Чужая база сдвигается между страницами, и тайтл приходит дважды, а страница бывает и пустой посередине
    const known = new Set(reset ? [] : items.value.map(keyOf))
    let page = await fetchPage(next.value)
    let fresh: Item[] = []
    for (let empty = 0; ; empty++) {
      if (own !== run) return
      fresh = page.items.filter(i => !known.has(keyOf(i)) && known.add(keyOf(i)))
      if (fresh.length || page.next == null) break
      if (empty === 5) { page.next = null; break }
      page = await fetchPage(page.next)
    }
    items.value = reset ? fresh : [...items.value, ...fresh]
    next.value = page.next
  }
  catch (e) { if (own === run) { error.value = e; emit('fail') } }
  finally { if (own === run) pending.value = false }
  // Короткая страница на высоком экране: конец всё ещё на виду, а наблюдатель молчит, пока ничего не сдвинулось
  await nextTick()
  if (own === run && !error.value && end.value && end.value.getBoundingClientRect().top < innerHeight + 900) load()
}
// Вернулись «назад» со страницы тайтла: то же место каталога, а не его начало
const kept = history.state?.forward ? gridMemory.get(key.value) : undefined
if (kept) { items.value = kept.items as Item[]; next.value = kept.next; pending.value = false; total.value = kept.total; onMounted(() => emit('total', kept.total)) }
watch(key, () => load(true), { immediate: !kept })
onBeforeUnmount(() => { if (items.value.length && !error.value) keepGrid(key.value, { items: items.value, next: next.value, total: total.value }) })
const picked = usePicked()
watch(items, (list) => { if (props.pickable) picked.order = list.map(keyOf) }, { immediate: true })
const grid = computed(() => [props.view === 'list' ? 'tlines' : props.view === 'thumb' ? 'grid-posters grid-posters--thumb' : 'grid-posters', `is-${props.size}`, { 'is-picking': props.pickable && picked.on, 'grid-posters--long': props.path }])
const width = computed(() => (props.view === 'thumb' ? 360 : POSTER_W[props.size]))
defineExpose({ reload: () => load(true) })
useIntersectionObserver(end, ([e]) => { if (e?.isIntersecting && !error.value) load() }, { rootMargin: '900px' })
</script>

<template>
  <ErrorBlock v-if="error && !items.length" :error="error" @retry="load(true)" />
  <div v-else-if="pending && !items.length" :class="grid" aria-busy="true"><div v-for="n in 18" :key="n" class="sk" :class="view === 'list' ? 'h-20' : view === 'thumb' ? 'aspect-video' : 'aspect-[2/3]'" /></div>
  <slot v-else-if="!items.length" name="empty" />
  <div v-else :class="grid" :aria-busy="pending"><template v-for="(i, n) in items" :key="keyOf(i)"><DiscoverTile v-if="'provider' in i" :d="i" :shelf="explore && isPersonal(explore) ? explore : undefined" :place="n" /><TitleLine v-else-if="view === 'list'" :t="i" :pickable="pickable" /><TitleTile v-else :t="i" :still="view === 'thumb'" :w="width" :pickable="pickable" /></template></div>
  <div ref="end" />
  <div v-if="pending && items.length" class="grid place-items-center py-8 text-2xl text-fg-3"><Ic n="ph:circle-notch" class="spin" /></div>
  <p v-else-if="error && items.length" class="field__hint py-6">{{ $t('err.common') }} <button type="button" class="btn btn--text" @click="load(!next)">{{ $t('act.retry') }}</button></p>
</template>
